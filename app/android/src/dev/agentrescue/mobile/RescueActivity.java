package dev.agentrescue.mobile;

import android.app.Activity;
import android.os.Bundle;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.content.res.ColorStateList;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.text.InputType;
import android.text.InputFilter;
import android.text.Spanned;
import android.text.SpannableString;
import android.text.style.ForegroundColorSpan;
import android.text.style.StyleSpan;
import android.text.style.RelativeSizeSpan;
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
    private int bg, border, onAccent, mutedPanel;
    private LinearLayout root, nav, metricRow;
    private int metricCount;
    private GradientDrawable surface(int fill, int stroke, float radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill); g.setCornerRadius(dp(radius));
        if (stroke != 0) g.setStroke(dp(1),stroke);
        return g;
    }
    private RippleDrawable interactive(int fill,int stroke,float radius) {
        android.graphics.drawable.StateListDrawable states=new android.graphics.drawable.StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},surface(fill,accent,radius));
        states.addState(new int[]{},surface(fill,stroke,radius));
        return new RippleDrawable(ColorStateList.valueOf(dark ? 0x337fffff : 0x22000000),
            states,surface(Color.WHITE,0,radius));
    }
    private TextView label(String value,float size,int color,boolean medium) {
        TextView t=new TextView(this);
        t.setText(value); t.setTextSize(size); t.setTextColor(color);
        t.setTypeface(Typeface.create(medium ? "sans-serif-medium" : "sans-serif",Typeface.NORMAL));
        t.setIncludeFontPadding(false);
        t.setLineSpacing(dp(3),1f);
        return t;
    }
    private LinearLayout vertical() {
        LinearLayout v=new LinearLayout(this);v.setOrientation(LinearLayout.VERTICAL);return v;
    }
    private void space(LinearLayout parent,int amount) {
        View spacer=new View(this); parent.addView(spacer,new LinearLayout.LayoutParams(-1,dp(amount)));
        spacer.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    private void divider(LinearLayout parent) {
        View line=new View(this); line.setBackgroundColor(border);parent.addView(line,new LinearLayout.LayoutParams(-1,dp(1)));
        line.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    // Rust decides what is presented; Android handles keyboard, widgets and drawing.
    private void beginScreen(boolean isDark, String title) {
        dark=isDark;
        bg=dark?0xff101216:0xfff5f6f7;
        panel=dark?0xff191d23:0xffffffff;
        mutedPanel=dark?0xff242b33:0xffe9edf0;
        border=dark?0xff303741:0xffd9dfe4;
        foreground=dark?0xffeef1f5:0xff1a222c;
        secondary=dark?0xffb0bac6:0xff4f5b69;
        accent=dark?0xff91d5be:0xff17664e;
        onAccent=dark?0xff10251d:0xffffffff;
        getWindow().setStatusBarColor(bg);getWindow().setNavigationBarColor(bg);
        getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        root=vertical();root.setBackgroundColor(bg);
        root.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener(){
            @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets){
                view.setPadding(insets.getSystemWindowInsetLeft(),insets.getSystemWindowInsetTop(),insets.getSystemWindowInsetRight(),insets.getSystemWindowInsetBottom());
                return insets;
            }
        });
        LinearLayout toolbar=new LinearLayout(this);toolbar.setGravity(Gravity.CENTER_VERTICAL);toolbar.setPadding(dp(20),dp(14),dp(20),dp(14));
        TextView mark=label("AR",13,onAccent,true);mark.setGravity(Gravity.CENTER);
        mark.setBackground(surface(accent,0,7));mark.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        toolbar.addView(mark,new LinearLayout.LayoutParams(dp(32),dp(32)));
        TextView brand=label("Agent Rescue",19,foreground,true);
        LinearLayout.LayoutParams brandParams=new LinearLayout.LayoutParams(0,-2,1);brandParams.leftMargin=dp(10);
        toolbar.addView(brand,brandParams);
        TextView capsule=label("LOCAL",11,accent,true);capsule.setLetterSpacing(.08f);capsule.setPadding(dp(8),dp(6),dp(8),dp(6));
        capsule.setBackground(surface(panel,border,5));toolbar.addView(capsule,new LinearLayout.LayoutParams(-2,-2));
        root.addView(toolbar,new LinearLayout.LayoutParams(-1,-2));divider(root);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setClipToPadding(false);
        content=vertical();content.setPadding(dp(20),dp(22),dp(20),dp(25));content.setFocusableInTouchMode(true);
        TextView page=label(title,30,foreground,true);if(android.os.Build.VERSION.SDK_INT>=28)page.setAccessibilityHeading(true);
        content.addView(page,new LinearLayout.LayoutParams(-1,-2));space(content,9);
        scroll.addView(content,new ScrollView.LayoutParams(-1,-2));root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        nav=new LinearLayout(this);nav.setGravity(Gravity.CENTER);nav.setPadding(dp(8),dp(7),dp(8),dp(7));
        nav.setBackgroundColor(panel);nav.setVisibility(View.GONE);
        root.addView(nav,new LinearLayout.LayoutParams(-1,-2));
        input=null;metricRow=null;metricCount=0;setContentView(root);root.requestApplyInsets();
    }
    private void addText(String value,int role) {
        metricRow=null;metricCount=0;
        if(role==2){space(content,18);divider(content);space(content,13);}
        TextView text=label(value,role==2?14:role==3?25:role==4?22:role==1?14:16,role==1?secondary:foreground,role>=2);
        if(role==2){text.setLetterSpacing(.035f);}
        if(role>=2&&android.os.Build.VERSION.SDK_INT>=28)text.setAccessibilityHeading(true);
        text.setPadding(0,dp(role==3?16:5),0,dp(5));
        content.addView(text,new LinearLayout.LayoutParams(-1,-2));
    }
    private void addMetric(String title,String value) {
        if(metricRow==null||metricCount>=2){
            metricRow=new LinearLayout(this);metricRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams row=new LinearLayout.LayoutParams(-1,-2);row.topMargin=dp(10);
            content.addView(metricRow,row);metricCount=0;
        }
        LinearLayout tile=vertical();tile.setPadding(dp(14),dp(13),dp(14),dp(13));tile.setBackground(surface(panel,border,10));
        TextView number=label(value,29,accent,true);number.setTypeface(Typeface.create("monospace",Typeface.NORMAL));
        tile.addView(number,new LinearLayout.LayoutParams(-1,-2));space(tile,6);
        tile.addView(label(title,13,secondary,true),new LinearLayout.LayoutParams(-1,-2));
        LinearLayout.LayoutParams tileParams=new LinearLayout.LayoutParams(0,-2,1);
        if(metricCount==1)tileParams.leftMargin=dp(10);
        metricRow.addView(tile,tileParams);metricCount++;
    }
    private View.OnClickListener click(final int action) {
        return new View.OnClickListener(){@Override public void onClick(View view){
            if(session!=0)nativeAction(session,action,input==null?"":input.getText().toString());
        }};
    }
    private void addRow(int action,String title,String detail,String badge) {
        metricRow=null;metricCount=0;
        // TextView and compound layout retain standard talkback semantics; a single
        // native Button is the actionable row, with title and metadata on separate lines.
        Button row=new Button(this);row.setAllCaps(false);
        String description=title+"\n"+detail+"  ·  "+badge;
        SpannableString styled=new SpannableString(description);
        if(!title.isEmpty()){
            styled.setSpan(new StyleSpan(Typeface.BOLD),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            styled.setSpan(new RelativeSizeSpan(1.12f),0,title.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        styled.setSpan(new ForegroundColorSpan(secondary),title.length()+1,description.length(),Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        row.setText(styled);row.setContentDescription(description);
        row.setTextSize(15);row.setTextColor(foreground);row.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        row.setTypeface(Typeface.create("sans-serif",Typeface.NORMAL));row.setPadding(dp(16),dp(14),dp(16),dp(14));
        row.setMinHeight(dp(76));row.setMinimumHeight(dp(76));row.setMaxLines(8);
        row.setBackground(interactive(panel,border,10));row.setBackgroundTintList(null);
        LinearLayout.LayoutParams r=new LinearLayout.LayoutParams(-1,-2);r.topMargin=dp(9);
        row.setOnClickListener(click(action));content.addView(row,r);
    }
    private void addInput(String title,String value,boolean numeric) {
        metricRow=null;metricCount=0;space(content,14);
        TextView fieldLabel=label(title,14,secondary,true);
        input=new EditText(this);input.setId(View.generateViewId());input.setSingleLine(true);
        input.setFilters(new InputFilter[]{new InputFilter(){
            @Override public CharSequence filter(CharSequence source,int start,int end,Spanned dest,int dstart,int dend){
                if(dest.length()-(dend-dstart)+(end-start)>1024){
                    Toast.makeText(RescueActivity.this,"Input too long; text was not inserted",Toast.LENGTH_SHORT).show();
                    return dest.subSequence(dstart,dend);
                }return null;
            }
        }});
        input.setInputType(numeric?InputType.TYPE_CLASS_NUMBER:InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        input.setTextColor(foreground);input.setHintTextColor(secondary);input.setBackground(surface(panel,border,10));
        input.setTextSize(17);input.setText(value);input.setHint(numeric?"0–100":"Enter name");
        input.setMinHeight(dp(56));input.setPadding(dp(14),dp(12),dp(14),dp(12));
        fieldLabel.setLabelFor(input.getId());
        content.addView(fieldLabel,new LinearLayout.LayoutParams(-1,-2));space(content,8);
        content.addView(input,new LinearLayout.LayoutParams(-1,-2));space(content,14);
    }
    private void addButton(int action,String title,boolean primary) {
        metricRow=null;metricCount=0;
        Button button=new Button(this);button.setAllCaps(false);button.setText(title);button.setTextSize(15);
        button.setTextColor(primary?onAccent:foreground);button.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        button.setMinHeight(dp(50));button.setMinimumHeight(dp(50));button.setPadding(dp(16),dp(11),dp(16),dp(11));
        button.setBackground(interactive(primary?accent:panel,primary?0:border,9));button.setBackgroundTintList(null);
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);p.topMargin=dp(10);
        button.setOnClickListener(click(action));content.addView(button,p);
    }
    private void addNav(int action,String title,boolean selected) {
        nav.setVisibility(View.VISIBLE);
        Button item=new Button(this);item.setAllCaps(false);item.setText(title);item.setTextSize(13);
        item.setTextColor(selected?accent:secondary);item.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        item.setMinHeight(dp(52));item.setMinimumHeight(dp(52));item.setPadding(dp(2),dp(8),dp(2),dp(8));
        item.setGravity(Gravity.CENTER);item.setBackground(interactive(selected?mutedPanel:panel,0,7));item.setBackgroundTintList(null);
        item.setSelected(selected);item.setOnClickListener(click(action));
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(0,-2,1);p.leftMargin=dp(2);p.rightMargin=dp(2);nav.addView(item,p);
    }
}
