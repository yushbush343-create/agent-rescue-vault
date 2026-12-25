package dev.agentrescue.mobile;

public class MotionPolicyTest {
    private static void expect(MotionPolicy.Plan plan, MotionPolicy.Target target, int ms, int dp, float alpha) {
        if (plan.target != target || plan.durationMs != ms || plan.translationDp != dp || plan.initialAlpha != alpha) {
            throw new AssertionError("Unexpected motion plan: " + plan.target + ", " + plan.durationMs);
        }
    }
    public static void main(String[] args) {
        int checked = 0;
        for (boolean requested : new boolean[]{true,false})
            for (boolean enabled : new boolean[]{true,false})
                for (boolean exploration : new boolean[]{true,false})
                    for (boolean same : new boolean[]{true,false})
                        for (boolean changed : new boolean[]{true,false}) {
                            MotionPolicy.Plan p = MotionPolicy.plan(requested, enabled, exploration,
                                "tasks:project-a:task-1", same ? "tasks:project-a:task-1" : "tasks:project-a:task-2", changed);
                            if (!requested || !enabled || exploration || (same && !changed)) {
                                expect(p, MotionPolicy.Target.NONE, 0, 0, 1f);
                            } else if (!same) {
                                expect(p, MotionPolicy.Target.CONTENT, 180, 6, .92f);
                            } else {
                                expect(p, MotionPolicy.Target.CONFIRMED_FEEDBACK, 120, 0, .96f);
                            }
                            checked++;
                        }
        for (String unknown : new String[]{null,""}) {
            expect(MotionPolicy.plan(true,true,false,unknown,"projects",true), MotionPolicy.Target.NONE,0,0,1f);
            expect(MotionPolicy.plan(true,true,false,"projects",unknown,true), MotionPolicy.Target.NONE,0,0,1f);
            checked += 2;
        }
        System.out.println("Motion policy: " + checked + " cases passed");
    }
}
