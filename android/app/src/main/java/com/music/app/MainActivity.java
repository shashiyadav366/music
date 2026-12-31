package com.music.app;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.view.Gravity;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

public class MainActivity extends Activity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setPadding(dp(24), dp(24), dp(24), dp(24));
        root.setBackgroundColor(Color.parseColor("#121212"));

        TextView title = new TextView(this);
        title.setText(R.string.app_name);
        title.setTextSize(36);
        title.setTypeface(title.getTypeface(), android.graphics.Typeface.BOLD);
        title.setTextColor(Color.WHITE);
        title.setGravity(Gravity.CENTER);

        TextView subtitle = new TextView(this);
        subtitle.setText("Apple Music (Rust) — basic Android build");
        subtitle.setTextSize(16);
        subtitle.setTextColor(Color.parseColor("#BBBBBB"));
        subtitle.setGravity(Gravity.CENTER);

        TextView body = new TextView(this);
        body.setText("This APK is a basic Android shell built by GitHub Actions "
                + "with no signing keys. The full desktop player is the Rust "
                + "workspace in the repository root.");
        body.setTextSize(14);
        body.setTextColor(Color.parseColor("#999999"));
        body.setGravity(Gravity.CENTER);

        Button button = new Button(this);
        button.setText("Play");
        button.setOnClickListener(v -> Toast.makeText(
                this, "Basic build: player not included yet", Toast.LENGTH_SHORT).show());

        LinearLayout.LayoutParams gap = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        gap.topMargin = dp(16);

        root.addView(title);
        root.addView(subtitle, gap);
        root.addView(body, gap);
        root.addView(button, gap);

        setContentView(root);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
