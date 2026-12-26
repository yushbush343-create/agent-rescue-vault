package dev.agentrescue.mobile;

/** Platform layout policy; no project or task logic. Values are density-independent. */
final class LayoutPolicy {
    private LayoutPolicy() {}
    static int gutter(int widthDp) { return widthDp < 360 ? 12 : widthDp < 600 ? 16 : 24; }
    static boolean rail(int widthDp, int heightDp, float scale) {
        return widthDp >= 600 || (widthDp >= 480 && heightDp < 400);
    }
    static int metricColumns(int widthDp, float scale) {
        return widthDp - 2 * gutter(widthDp) >= 300 && scale <= 1.3f ? 2 : 1;
    }
    static int legendColumns(int widthDp, float scale) {
        return widthDp - 2 * gutter(widthDp) >= 320 && scale <= 1.25f ? 2 : 1;
    }
    static int navColumns(int widthDp, float scale, int count) {
        if(count <= 2) return count;
        // A fifth destination must not compress labels into narrow 58dp slots.
        // Match the native row's 6dp outer padding and 2dp margins per item.
        float effectiveWidth=(widthDp-12-4*count)/Math.max(1f,scale);
        if(count == 5) return effectiveWidth >= 5*68 ? count : 3;
        return widthDp / Math.max(1f, scale) >= 320 ? count : 2;
    }
    static int motionMs(boolean animate, boolean enabled, boolean sameDestination) {
        return animate && enabled && !sameDestination ? 180 : 0;
    }
}
