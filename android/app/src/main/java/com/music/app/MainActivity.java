package com.music.app;

import android.app.Activity;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

public class MainActivity extends Activity {

    // The desktop Rust core (libam_android.so, containing am-auth) does the
    // sign-in: SRP password step, 2FA and media token exchange.
    private static String coreInfo = "Rust core not loaded";
    static {
        try {
            System.loadLibrary("am_android");
            coreInfo = nativeVersion();
        } catch (UnsatisfiedLinkError | Exception e) {
            coreInfo = "Rust core failed to load";
        }
    }

    private static native String nativeVersion();
    private static native String nativeSignIn(String email, String password, String dataDir);
    private static native String nativeVerify(String code);

    private static final String PREFS = "music_session";

    private EditText emailField;
    private EditText passwordField;
    private EditText codeField;
    private Button signInButton;
    private Button verifyButton;
    private Button signOutButton;
    private TextView statusView;
    private SharedPreferences prefs;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        prefs = getSharedPreferences(PREFS, MODE_PRIVATE);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(24), dp(32), dp(24), dp(24));
        root.setBackgroundColor(Color.parseColor("#121212"));

        TextView title = new TextView(this);
        title.setText(R.string.app_name);
        title.setTextSize(36);
        title.setTypeface(title.getTypeface(), android.graphics.Typeface.BOLD);
        title.setTextColor(Color.WHITE);

        TextView coreView = new TextView(this);
        coreView.setText(coreInfo);
        coreView.setTextSize(12);
        coreView.setTextColor(Color.parseColor("#777777"));

        statusView = new TextView(this);
        statusView.setTextSize(15);
        statusView.setTextColor(Color.parseColor("#BBBBBB"));

        emailField = new EditText(this);
        emailField.setHint("Apple ID email");
        emailField.setTextColor(Color.WHITE);
        emailField.setHintTextColor(Color.parseColor("#888888"));
        emailField.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS);

        passwordField = new EditText(this);
        passwordField.setHint("Password");
        passwordField.setTextColor(Color.WHITE);
        passwordField.setHintTextColor(Color.parseColor("#888888"));
        passwordField.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);

        codeField = new EditText(this);
        codeField.setHint("6-digit code");
        codeField.setTextColor(Color.WHITE);
        codeField.setHintTextColor(Color.parseColor("#888888"));
        codeField.setInputType(InputType.TYPE_CLASS_NUMBER);

        signInButton = new Button(this);
        signInButton.setText("Sign in");
        signInButton.setOnClickListener(v -> signIn());

        verifyButton = new Button(this);
        verifyButton.setText("Verify code");
        verifyButton.setVisibility(View.GONE);
        verifyButton.setOnClickListener(v -> verify());

        signOutButton = new Button(this);
        signOutButton.setText("Sign out");
        signOutButton.setVisibility(View.GONE);
        signOutButton.setOnClickListener(v -> signOut());

        LinearLayout.LayoutParams gap = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        gap.topMargin = dp(14);

        root.addView(title);
        root.addView(coreView, gap);
        root.addView(statusView, gap);
        root.addView(emailField, gap);
        root.addView(passwordField, gap);
        root.addView(signInButton, gap);
        root.addView(codeField, gap);
        root.addView(verifyButton, gap);
        root.addView(signOutButton, gap);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(Color.parseColor("#121212"));
        scroll.addView(root);
        setContentView(scroll);

        showSessionState();
    }

    private void showSessionState() {
        String name = prefs.getString("display_name", "");
        String token = prefs.getString("media_user_token", "");
        boolean signedIn = !token.isEmpty();
        emailField.setVisibility(signedIn ? View.GONE : View.VISIBLE);
        passwordField.setVisibility(signedIn ? View.GONE : View.VISIBLE);
        signInButton.setVisibility(signedIn ? View.GONE : View.VISIBLE);
        signOutButton.setVisibility(signedIn ? View.VISIBLE : View.GONE);
        codeField.setVisibility(View.GONE);
        verifyButton.setVisibility(View.GONE);
        statusView.setText(signedIn
                ? "Signed in as " + name + "\nCatalogue and playback arrive in the next phase."
                : "Sign in with your Apple ID to use the ported desktop core.");
    }

    private void signOut() {
        prefs.edit().clear().apply();
        emailField.setText("");
        passwordField.setText("");
        codeField.setText("");
        showSessionState();
    }

    private void signIn() {
        String email = emailField.getText().toString().trim();
        String password = passwordField.getText().toString();
        if (email.isEmpty() || password.isEmpty()) {
            statusView.setText("Enter your Apple ID email and password.");
            return;
        }
        setBusy(true);
        statusView.setText("Signing in through the Rust core…");
        String dataDir = getFilesDir().getAbsolutePath();
        new Thread(() -> {
            String result = nativeSignIn(email, password, dataDir);
            runOnUiThread(() -> {
                setBusy(false);
                handleResult(result);
            });
        }).start();
    }

    private void verify() {
        String code = codeField.getText().toString().trim();
        if (code.isEmpty()) {
            statusView.setText("Enter the 6-digit code Apple sent you.");
            return;
        }
        setBusy(true);
        statusView.setText("Verifying…");
        new Thread(() -> {
            String result = nativeVerify(code);
            runOnUiThread(() -> {
                setBusy(false);
                handleResult(result);
            });
        }).start();
    }

    private void handleResult(String result) {
        if (result == null || result.isEmpty()) {
            statusView.setText("Empty answer from the Rust core.");
            return;
        }
        if (result.startsWith("OK|")) {
            String[] parts = result.split("\\|", 4);
            String name = parts.length > 1 ? parts[1] : "";
            String storefront = parts.length > 2 ? parts[2] : "";
            String token = parts.length > 3 ? parts[3] : "";
            prefs.edit()
                    .putString("display_name", name)
                    .putString("storefront", storefront)
                    .putString("media_user_token", token)
                    .apply();
            showSessionState();
        } else if (result.startsWith("2FA|")) {
            codeField.setVisibility(View.VISIBLE);
            verifyButton.setVisibility(View.VISIBLE);
            statusView.setText(result.substring(4) + ".\nEnter the code above.");
        } else if (result.startsWith("ERR|")) {
            statusView.setText(result.substring(4));
        } else {
            statusView.setText(result);
        }
    }

    private void setBusy(boolean busy) {
        signInButton.setEnabled(!busy);
        verifyButton.setEnabled(!busy);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
