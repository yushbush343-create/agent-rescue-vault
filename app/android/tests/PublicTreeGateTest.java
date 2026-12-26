package dev.agentrescue.mobile;
public class PublicTreeGateTest {
    private static int checked;
    private static void ok(boolean pass){if(!pass)throw new AssertionError("case "+checked);checked++;}
    public static void main(String[] args){
        RescueActivity.PublicTreeGate gate=new RescueActivity.PublicTreeGate();
        ok(!gate.busy());
        Object a=gate.newAttempt();
        ok(gate.isLatest(a));
        ok(gate.claim(a) && gate.busy());
        ok(!gate.claim(a));
        ok(gate.complete(a) && !gate.busy());
        ok(!gate.complete(a));
        Object b=gate.newAttempt();
        ok(gate.claim(b));
        gate.discard();
        ok(gate.busy() && !gate.isLatest(b));
        Object c=gate.newAttempt();
        ok(gate.isLatest(c)&&!gate.claim(c));
        ok(!gate.complete(b)&&!gate.busy());
        ok(!gate.complete(b)&&gate.isLatest(c));
        gate.discard();
        ok(!gate.isLatest(c));
        Object d=gate.newAttempt();
        ok(gate.claim(d));
        ok(!gate.complete(b)&&gate.busy());
        ok(gate.complete(d)&&!gate.busy());
        new RescueActivity.PublicTreeGate().discard();
        String exact="a".repeat(512*1024);
        ok(RescueActivity.PublicTreeGate.checkedJson(exact).equals(exact));
        ok(RescueActivity.PublicTreeGate.checkedJson(exact+"a").isEmpty());
        String multibyte="界".repeat(174763);
        ok(multibyte.length()<512*1024 && RescueActivity.PublicTreeGate.checkedJson(multibyte).isEmpty());
        ok(RescueActivity.PublicTreeGate.checkedJson(null).isEmpty());
        ok(RescueActivity.PublicTreeGate.checkedJson("").isEmpty());
        System.out.println("Public tree policy: "+checked+" cases passed");
    }
}
