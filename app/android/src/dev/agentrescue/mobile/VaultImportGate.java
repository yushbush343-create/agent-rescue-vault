package dev.agentrescue.mobile;

/**
 * Main-thread-only ownership state for one read-only vault picker/worker.
 * A discarded operation retains its ticket until the actual result or worker
 * completion, so it can never release the lock of a newer request.
 */
final class VaultImportGate {
    private static final int FIRST = 17309;
    private static final int LAST = 65535;

    static final class Ticket {
        final long owner;
        final int request;
        final String path;
        private final Object attempt;
        private boolean reading;
        private boolean discard;
        private Ticket(long owner, int request, String path, Object attempt) {
            this.owner = owner;
            this.request = request;
            this.path = path;
            this.attempt = attempt;
        }
        boolean discarded() { return discard; }
    }

    private int next = FIRST;
    private Ticket active;
    private Object latestAttempt;

    static boolean isVaultRequest(int request) {
        return request >= FIRST && request <= LAST;
    }

    boolean busy() { return active != null; }
    boolean isCurrent(Ticket ticket) { return ticket != null && ticket == active; }
    int nextRequest() { return next; }

    /** Only the next integer is preserved across recreation, never the ticket. */
    void restoreNextRequest(int restored) {
        if (restored >= FIRST && restored <= LAST + 1) next = Math.max(next, restored);
    }

    /** Identify a native launch attempt, including a deferred immediate failure. */
    Object newAttempt() {
        latestAttempt = new Object();
        return latestAttempt;
    }
    boolean isLatestAttempt(Object attempt) {
        return attempt != null && attempt == latestAttempt;
    }

    Ticket begin(long owner, String path, Object attempt) {
        if (owner == 0 || path == null || active != null || next > LAST
                || !isLatestAttempt(attempt)) return null;
        active = new Ticket(owner, next++, path, attempt);
        return active;
    }

    /** Accept exactly one result matching the active picker and its original session. */
    Ticket claimPicker(long owner, int request) {
        if (active == null || active.owner != owner || active.request != request || active.reading)
            return null;
        active.reading = true;
        return active;
    }

    /** Return whether this completion is still authorized for delivery. */
    boolean complete(Ticket ticket, long owner) {
        if (!isCurrent(ticket)) return false;
        active = null;
        return owner != 0 && ticket.owner == owner && !ticket.discard
                && isLatestAttempt(ticket.attempt);
    }

    /** Mark canceled without permitting replacement until completion. */
    boolean discard() {
        latestAttempt = null;
        if (active == null || active.discard) return false;
        active.discard = true;
        return true;
    }

    void destroy() {
        discard();
        active = null;
    }
}
