package com.music.app;

import android.app.Activity;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.os.Bundle;
import android.text.InputType;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.ArrayList;

public class MainActivity extends Activity {

    // The desktop Rust core (libam_android.so) does sign-in, catalogue
    // search and AppleTrackSource streaming (FairPlay decrypt + decode).
    // This activity only draws screens and owns the AudioTrack; the Rust
    // playback thread pushes PCM into configureAudio/writeAudio below.
    private static String coreInfo = "Rust core not loaded";
    private static boolean coreLoaded = false;
    static {
        try {
            System.loadLibrary("am_android");
            coreInfo = nativeVersion();
            coreLoaded = true;
        } catch (UnsatisfiedLinkError | Exception e) {
            coreInfo = "Rust core failed to load";
        }
    }

    private static native String nativeVersion();
    private static native String nativeSignIn(String email, String password, String dataDir);
    private static native String nativeVerify(String code);
    private static native String nativeSearch(String query, String dataDir);
    private static native void nativeSetPlayer(Object player);
    private static native void nativePlay(String songId, String dataDir);
    private static native void nativePlayPreview(String songId, String dataDir);
    private static native void nativeSetPaused(boolean paused);
    private static native void nativeStop();

    private static final String PREFS = "music_session";

    private EditText emailField;
    private EditText passwordField;
    private EditText codeField;
    private EditText searchField;
    private Button signInButton;
    private Button verifyButton;
    private Button signOutButton;
    private Button searchButton;
    private Button pauseButton;
    private Button stopButton;
    private TextView statusView;
    private TextView nowPlayingView;
    private ListView resultsList;
    private SharedPreferences prefs;

    private volatile AudioTrack audioTrack;
    private final ArrayList<String> resultIds = new ArrayList<>();
    private final ArrayList<String> resultRows = new ArrayList<>();
    private boolean paused = false;
    private String currentTitle = "";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        prefs = getSharedPreferences(PREFS, MODE_PRIVATE);
        if (coreLoaded) {
            nativeSetPlayer(this);
        }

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

        nowPlayingView = new TextView(this);
        nowPlayingView.setTextSize(16);
        nowPlayingView.setTypeface(nowPlayingView.getTypeface(), android.graphics.Typeface.BOLD);
        nowPlayingView.setTextColor(Color.WHITE);
        nowPlayingView.setVisibility(View.GONE);

        emailField = styledField("Apple ID email",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS);
        passwordField = styledField("Password",
                InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        codeField = styledField("6-digit code", InputType.TYPE_CLASS_NUMBER);
        searchField = styledField("Search songs", InputType.TYPE_CLASS_TEXT);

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

        searchButton = new Button(this);
        searchButton.setText("Search");
        searchButton.setVisibility(View.GONE);
        searchButton.setOnClickListener(v -> search());

        resultsList = new ListView(this);
        resultsList.setVisibility(View.GONE);
        resultsList.setBackgroundColor(Color.parseColor("#1A1A1A"));
        resultsList.setOnItemClickListener((parent, view, position, id) -> playAt(position));

        pauseButton = new Button(this);
        pauseButton.setText("Pause");
        pauseButton.setVisibility(View.GONE);
        pauseButton.setOnClickListener(v -> {
            paused = !paused;
            nativeSetPaused(paused);
            pauseButton.setText(paused ? "Resume" : "Pause");
            if (!currentTitle.isEmpty()) {
                nowPlayingView.setText((paused ? "Paused: " : "Playing: ") + currentTitle);
            }
        });

        stopButton = new Button(this);
        stopButton.setText("Stop");
        stopButton.setVisibility(View.GONE);
        stopButton.setOnClickListener(v -> stopPlayback());

        LinearLayout.LayoutParams gap = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        gap.topMargin = dp(14);
        LinearLayout.LayoutParams listGap = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(280));
        listGap.topMargin = dp(14);

        root.addView(title);
        root.addView(coreView, gap);
        root.addView(statusView, gap);
        root.addView(nowPlayingView, gap);
        root.addView(emailField, gap);
        root.addView(passwordField, gap);
        root.addView(signInButton, gap);
        root.addView(codeField, gap);
        root.addView(verifyButton, gap);
        root.addView(signOutButton, gap);
        root.addView(searchField, gap);
        root.addView(searchButton, gap);
        root.addView(resultsList, listGap);
        root.addView(pauseButton, gap);
        root.addView(stopButton, gap);

        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(Color.parseColor("#121212"));
        scroll.addView(root);
        setContentView(scroll);

        showSessionState();
    }

    private EditText styledField(String hint, int inputType) {
        EditText field = new EditText(this);
        field.setHint(hint);
        field.setTextColor(Color.WHITE);
        field.setHintTextColor(Color.parseColor("#888888"));
        field.setInputType(inputType);
        return field;
    }

    // --- Callbacks from the Rust playback thread (not the UI thread) ---

    public void configureAudio(int sampleRate, int channels, int encoding) {
        releaseTrack();
        int channelMask = channels >= 2
                ? AudioFormat.CHANNEL_OUT_STEREO
                : AudioFormat.CHANNEL_OUT_MONO;
        int enc = encoding == 0
                ? AudioFormat.ENCODING_PCM_FLOAT
                : AudioFormat.ENCODING_PCM_16BIT;
        AudioAttributes attrs = new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build();
        AudioFormat format = new AudioFormat.Builder()
                .setSampleRate(sampleRate)
                .setChannelMask(channelMask)
                .setEncoding(enc)
                .build();
        int minBuffer = AudioTrack.getMinBufferSize(sampleRate, channelMask, enc);
        AudioTrack track = new AudioTrack(attrs, format, Math.max(minBuffer * 2, 4096),
                // 0 == AUDIO_SESSION_ID_GENERATE (hidden SDK constant): new session id.
                AudioTrack.MODE_STREAM, 0);
        audioTrack = track;
        track.play();
        runOnUiThread(() -> nowPlayingView.setText(
                "Playing: " + currentTitle + " (" + sampleRate + " Hz)"));
    }

    public int writeAudio(byte[] data, int offset, int length) {
        AudioTrack track = audioTrack;
        if (track == null) {
            return length;
        }
        // The 3-arg write blocks until the data is consumed (WRITE_BLOCK semantics).
        return track.write(data, offset, length);
    }

    public void onNativeStatus(String message) {
        runOnUiThread(() -> statusView.setText(message));
    }

    private void releaseTrack() {
        AudioTrack track = audioTrack;
        audioTrack = null;
        if (track != null) {
            try {
                track.pause();
                track.flush();
                track.stop();
            } catch (IllegalStateException ignored) {
            }
            track.release();
        }
    }

    // --- Session UI ---

    private void showSessionState() {
        String name = prefs.getString("display_name", "");
        String token = prefs.getString("media_user_token", "");
        boolean signedIn = !token.isEmpty();
        int loginVis = signedIn ? View.GONE : View.VISIBLE;
        int playerVis = signedIn ? View.VISIBLE : View.GONE;
        emailField.setVisibility(loginVis);
        passwordField.setVisibility(loginVis);
        signInButton.setVisibility(loginVis);
        signOutButton.setVisibility(playerVis);
        // Search and previews work with no sign-in at all; the login
        // block above is optional and only unlocks full songs.
        searchField.setVisibility(View.VISIBLE);
        searchButton.setVisibility(View.VISIBLE);
        resultsList.setVisibility(View.VISIBLE);
        pauseButton.setVisibility(View.VISIBLE);
        stopButton.setVisibility(View.VISIBLE);
        codeField.setVisibility(View.GONE);
        verifyButton.setVisibility(View.GONE);
        statusView.setText(signedIn
                ? "Signed in as " + name + ". Search a song and tap it to play."
                : "Search and tap a song to hear a preview — no sign-in needed. Sign in (optional) for full songs.");
    }

    private void signOut() {
        stopPlayback();
        prefs.edit().clear().apply();
        emailField.setText("");
        passwordField.setText("");
        codeField.setText("");
        searchField.setText("");
        clearResults();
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

    // --- Search and playback ---

    private void clearResults() {
        resultIds.clear();
        resultRows.clear();
        ArrayAdapter<String> adapter = new ArrayAdapter<>(this,
                android.R.layout.simple_list_item_1, resultRows);
        resultsList.setAdapter(adapter);
    }

    private void search() {
        String query = searchField.getText().toString().trim();
        if (query.isEmpty()) {
            statusView.setText("Type a song, artist or album to search.");
            return;
        }
        setBusy(true);
        statusView.setText("Searching…");
        String dataDir = getFilesDir().getAbsolutePath();
        new Thread(() -> {
            String result = nativeSearch(query, dataDir);
            runOnUiThread(() -> {
                setBusy(false);
                handleSearch(result);
            });
        }).start();
    }

    private void handleSearch(String result) {
        if (result == null || result.isEmpty()) {
            statusView.setText("Empty search answer.");
            return;
        }
        if (result.startsWith("ERR|")) {
            statusView.setText(result.substring(4));
            return;
        }
        resultIds.clear();
        resultRows.clear();
        for (String line : result.split("\n")) {
            String[] parts = line.split("\t", -1);
            if (parts.length < 4) {
                continue;
            }
            resultIds.add(parts[0]);
            resultRows.add(parts[1] + "\n" + parts[2] + " — " + parts[3]);
        }
        ArrayAdapter<String> adapter = new ArrayAdapter<>(this,
                android.R.layout.simple_list_item_1, resultRows);
        resultsList.setAdapter(adapter);
        statusView.setText(resultRows.size() + " songs. Tap one to play.");
    }

    private void playAt(int position) {
        if (position < 0 || position >= resultIds.size()) {
            return;
        }
        currentTitle = resultRows.get(position).split("\n")[0];
        paused = false;
        pauseButton.setText("Pause");
        nowPlayingView.setVisibility(View.VISIBLE);
        nowPlayingView.setText("Loading: " + currentTitle);
        boolean signedIn = !prefs.getString("media_user_token", "").isEmpty();
        String dataDir = getFilesDir().getAbsolutePath();
        if (signedIn) {
            statusView.setText("Opening full stream through the Rust core…");
            nativePlay(resultIds.get(position), dataDir);
        } else {
            statusView.setText("Loading preview (sign in for the full song)…");
            nativePlayPreview(resultIds.get(position), dataDir);
        }
    }

    private void stopPlayback() {
        nativeStop();
        releaseTrack();
        paused = false;
        pauseButton.setText("Pause");
        nowPlayingView.setVisibility(View.GONE);
        currentTitle = "";
    }

    private void setBusy(boolean busy) {
        signInButton.setEnabled(!busy);
        verifyButton.setEnabled(!busy);
        searchButton.setEnabled(!busy);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    @Override
    protected void onDestroy() {
        stopPlayback();
        super.onDestroy();
    }
}
