package dev.agentrescue.mobile;

import android.app.Activity;
import android.os.Bundle;
import android.content.res.Configuration;
import android.graphics.Color;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.text.InputType;
import android.text.InputFilter;
import android.text.Spanned;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

/** Android lifecycle, concrete native widgets and callback bridge only.
 * All screen selection, state, validation and domain operations live in Rust.
 */
public final class RescueActivity extends Activity {
    static { System.loadLibrary("rescue_android"); }
    private native long nativeCreate(String privatePath, boolean systemDark);
    private native void nativeAction(long session, int action, String value);
    private native void nativeConfiguration(long session, boolean systemDark);
    private native void nativeDestroy(long session);
    private native boolean nativeBack(long session);
    private native void nativeResume(long session);
    private long session;
    private LinearLayout content;
    private EditText input;
    private boolean dark;
    private int foreground;
    private int secondary;
    private int panel;
    private int accent;
    private boolean systemDark() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        session = nativeCreate(getFilesDir().getAbsolutePath(), systemDark());
    }
    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if (session != 0) nativeConfiguration(session, systemDark());
    }
    @Override public void onResume() {
        super.onResume();
        if (session != 0) nativeResume(session);
    }
    @Override public void onBackPressed() {
        if (session == 0 || !nativeBack(session)) super.onBackPressed();
    }
    @Override public void onDestroy() {
        if (session != 0) {
            nativeDestroy(session);
            session = 0;
        }
        super.onDestroy();
    }
    private int dp(float val) {
        return Math.round(val * getResources().getDisplayMetrics().density);
    }
    // Called synchronously by Rust exclusively on Android's UI thread.
    private void beginScreen(boolean isDark, String title) {
        dark = isDark;
        foreground = dark ? 0xfff2f5f9 : 0xff182337;
        secondary = dark ? 0xffb6c4d5 : 0xff46536a;
        panel = dark ? 0xff19283b : 0xfff0f4f8;
        accent = dark ? 0xff58dcb9 : 0xff096854;
        getWindow().setStatusBarColor(dark ? 0xff0d1420 : Color.WHITE);
        getWindow().setNavigationBarColor(dark ? 0xff0d1420 : Color.WHITE);
        getWindow().getDecorView().setSystemUiVisibility(dark ? 0 :
            View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(dark ? 0xff0d1420 : Color.WHITE);
        content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setFocusableInTouchMode(true);
        final int p = dp(20);
        content.setPadding(p,p,p,p);
        content.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets) {
                view.setPadding(p + insets.getSystemWindowInsetLeft(),
                    p + insets.getSystemWindowInsetTop(),
                    p + insets.getSystemWindowInsetRight(),
                    p + insets.getSystemWindowInsetBottom());
                return insets;
            }
        });
        scroll.addView(content, new ScrollView.LayoutParams(-1,-2));
        setContentView(scroll);
        input = null;
        addText(title, 2);
    }
    private void addText(String value, int role) {
        TextView text = new TextView(this);
        text.setText(value);
        text.setTextColor(role == 1 ? secondary : role == 2 ? accent : foreground);
        text.setTextSize(role == 2 ? 22 : 16);
        text.setPadding(0,dp(5),0,dp(5));
        if (role == 2 && android.os.Build.VERSION.SDK_INT >= 28) text.setAccessibilityHeading(true);
        content.addView(text,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addInput(String label, String value, boolean numeric) {
        TextView fieldLabel = new TextView(this);
        fieldLabel.setText(label);
        fieldLabel.setTextColor(foreground);
        fieldLabel.setTextSize(16);
        input = new EditText(this);
        input.setId(View.generateViewId());
        input.setSingleLine(true);
        // Reject overlong inserts (no silent truncation of pasted text).
        input.setFilters(new InputFilter[] { new InputFilter() {
            @Override public CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend) {
                if (dest.length() - (dend-dstart) + (end-start) > 1024) {
                    Toast.makeText(RescueActivity.this, "Input too long; text was not inserted", Toast.LENGTH_SHORT).show();
                    return dest.subSequence(dstart,dend);
                }
                return null;
            }
        } });
        input.setInputType(numeric ? InputType.TYPE_CLASS_NUMBER : InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        input.setTextColor(foreground);
        input.setHintTextColor(secondary);
        input.setBackgroundColor(panel);
        input.setText(value);
        input.setHint(label);
        input.setMinHeight(dp(56));
        input.setPadding(dp(12),0,dp(12),0);
        fieldLabel.setLabelFor(input.getId());
        content.addView(fieldLabel,new LinearLayout.LayoutParams(-1,-2));
        content.addView(input,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addButton(int action, String label) {
        Button button = new Button(this);
        button.setAllCaps(false);
        button.setText(label);
        button.setTextSize(16);
        button.setTextColor(foreground);
        button.setMinHeight(dp(54));
        button.setMinimumHeight(dp(54));
        button.setBackgroundTintList(android.content.res.ColorStateList.valueOf(panel));
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1,-2);
        params.setMargins(0,dp(3),0,dp(3));
        button.setOnClickListener(new View.OnClickListener() {
            @Override public void onClick(View view) {
                if (session != 0) nativeAction(session,action,input == null ? "" : input.getText().toString());
            }
        });
        content.addView(button,params);
    }
}
