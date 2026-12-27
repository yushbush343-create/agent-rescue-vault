package dev.agentrescue.mobile;

/** Pure presentation policy. No state mutation or external execution claims. */
final class MotionPolicy {
    private MotionPolicy() {}
    enum Target { NONE, CONTENT, CONFIRMED_FEEDBACK }
    static final class Plan {
        final Target target;
        final int durationMs;
        final int translationDp;
        final float initialAlpha;
        private Plan(Target target, int durationMs, int translationDp, float initialAlpha) {
            this.target = target;
            this.durationMs = durationMs;
            this.translationDp = translationDp;
            this.initialAlpha = initialAlpha;
        }
    }
    private static final Plan NONE = new Plan(Target.NONE, 0, 0, 1f);
    private static final Plan NAVIGATION = new Plan(Target.CONTENT, 180, 6, .92f);
    private static final Plan FEEDBACK = new Plan(Target.CONFIRMED_FEEDBACK, 120, 0, .85f);

    /**
     * Stable keys encode the actual destination, including selected entity where
     * relevant. A title is not an identity. Never pass a guessed success flag:
     * confirmedStateChange must describe a real committed change and the caller
     * must apply FEEDBACK only to its affected status/receipt view.
     * Initial composition, passive updates, accessibility mode and equal-state
     * refreshes stay completely still.
     */
    static Plan planForScreen(boolean requested,boolean systemEnabled,boolean touchExploration,
            String previousKey,String nextKey,boolean confirmedStateChange,String title,boolean pageJump){
        // Local offline intent/review/journal status is deliberately static; it
        // must not look like a remote-write success animation. Page focus jumps
        // must also remain still, including on other long review screens.
        if(pageJump||LayoutPolicy.offlineReplacementScreen(title)||LayoutPolicy.historicalCheckoutReview(title)||LayoutPolicy.checkoutPublicationScreen(title)||LayoutPolicy.checkoutHistoryScreen(title))return NONE;
        return plan(requested,systemEnabled,touchExploration,previousKey,nextKey,confirmedStateChange);
    }

    static Plan plan(boolean requested, boolean systemEnabled, boolean touchExploration,
                     String previousKey, String nextKey, boolean confirmedStateChange) {
        if (!requested || !systemEnabled || touchExploration || previousKey == null
                || previousKey.isEmpty() || nextKey == null || nextKey.isEmpty()) {
            return NONE;
        }
        if (!previousKey.equals(nextKey)) return NAVIGATION;
        return confirmedStateChange ? FEEDBACK : NONE;
    }
}
