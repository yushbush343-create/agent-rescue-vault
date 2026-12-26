package dev.agentrescue.mobile;

public class VaultImportGateTest {
    private static int checked;
    private static void ok(boolean condition) {
        if (!condition) throw new AssertionError("case " + checked);
        checked++;
    }
    private static VaultImportGate.Ticket begin(VaultImportGate gate,long owner,String path) {
        return gate.begin(owner,path,gate.newAttempt());
    }
    public static void main(String[] args) {
        VaultImportGate gate = new VaultImportGate();
        ok(!gate.busy());
        ok(begin(gate,0, "Plan.md") == null);
        Object firstAttempt=gate.newAttempt();
        VaultImportGate.Ticket first = gate.begin(10, "Plan.md",firstAttempt);
        ok(first != null && gate.busy() && first.owner == 10 && first.path.equals("Plan.md"));
        ok(gate.begin(10, "Other.md",firstAttempt) == null);
        ok(gate.claimPicker(10, first.request + 1) == null && gate.busy());
        ok(gate.claimPicker(11, first.request) == null && gate.busy());
        ok(gate.claimPicker(10, first.request) == first);
        ok(gate.claimPicker(10, first.request) == null && gate.busy());
        ok(gate.complete(first, 10) && !gate.busy());
        ok(!gate.complete(first, 10));
        VaultImportGate.Ticket second = begin(gate,10, "Other.md");
        ok(second.request != first.request);
        ok(gate.claimPicker(10, first.request) == null);
        ok(!gate.complete(first, 10) && gate.busy());
        ok(gate.discard() && gate.busy());
        ok(!gate.discard());
        ok(begin(gate,10, "Third.md") == null);
        ok(gate.claimPicker(10, second.request) == second);
        ok(second.discarded());
        ok(!gate.complete(second, 10) && !gate.busy());
        VaultImportGate.Ticket third = begin(gate,20, "Third.md");
        ok(gate.claimPicker(20, third.request) == third);
        ok(gate.discard() && !gate.complete(third, 20) && !gate.busy());
        VaultImportGate.Ticket fourth = begin(gate,20, "Fourth.md");
        ok(gate.claimPicker(20, fourth.request) == fourth);
        ok(!gate.complete(fourth, 21) && !gate.busy());
        VaultImportGate.Ticket fifth = begin(gate,20, "Fifth.md");
        int next = gate.nextRequest();
        gate.destroy();
        ok(!gate.busy() && !gate.complete(fifth, 20));
        VaultImportGate recreated = new VaultImportGate();
        recreated.restoreNextRequest(next);
        VaultImportGate.Ticket fresh = begin(recreated,30, "Fresh.md");
        ok(fresh.request > fifth.request);
        ok(recreated.claimPicker(30, fifth.request) == null);
        ok(recreated.claimPicker(30, fresh.request) == fresh);
        ok(recreated.complete(fresh, 30));
        recreated.restoreNextRequest(65535);
        VaultImportGate.Ticket last = begin(recreated,30, "Last.md");
        ok(last.request == 65535);
        ok(recreated.claimPicker(30, last.request) == last && recreated.complete(last, 30));
        ok(begin(recreated,30, "NoReuse.md") == null);
        ok(!VaultImportGate.isVaultRequest(17308) && VaultImportGate.isVaultRequest(first.request));
        ok(VaultImportGate.isVaultRequest(65535) && !VaultImportGate.isVaultRequest(65536));
        VaultImportGate failures=new VaultImportGate();
        Object rejected=failures.newAttempt();
        ok(failures.isLatestAttempt(rejected));
        ok(!failures.discard() && !failures.isLatestAttempt(rejected));
        Object oldAttempt=failures.newAttempt();
        VaultImportGate.Ticket old=failures.begin(40,"Old.md",oldAttempt);
        Object busyFailure=failures.newAttempt();
        ok(failures.begin(40,"Busy.md",busyFailure)==null);
        ok(!failures.isLatestAttempt(oldAttempt) && failures.isLatestAttempt(busyFailure));
        ok(!failures.complete(old,40) && !failures.busy());
        Object renewed=failures.newAttempt();
        ok(failures.isLatestAttempt(renewed) && !failures.isLatestAttempt(busyFailure));
        System.out.println("Vault import gate: " + checked + " cases passed");
    }
}
