#!/usr/bin/env python3
"""Source-level cross-language checkout contract, no native execution.

The JVM harness executes ownership transitions and reflects compiled methods.
This additional regression check ties those tested methods to the actual
Activity and Rust JNI dispatcher order. It is deliberately not a device,
thread-scheduling, publication, or durability test.
"""
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
JAVA = (HERE / "src/dev/agentrescue/mobile/RescueActivity.java").read_text()
RUST = (HERE.parent / "crates/rescue-android/src/ui/accessible.rs").read_text()
checked = 0


def compact(source):
    return re.sub(r"\s+", "", source)


def require(ok, label):
    global checked
    if not ok:
        raise SystemExit("Checkout bridge contract failed: " + label)
    checked += 1


def contains(source, *needles):
    return all(compact(needle) in compact(source) for needle in needles)


def ordered(source, *needles):
    source = compact(source)
    pos = 0
    for needle in needles:
        next_pos = source.find(compact(needle), pos)
        if next_pos < 0:
            return False
        pos = next_pos + len(compact(needle))
    return True


def java_method(name):
    match = re.search(r"\b(?:private|public|protected)\s+(?:static\s+)?[\w<>.]+\s+"
                      + re.escape(name) + r"\s*\(", JAVA)
    if match is None:
        raise SystemExit("Missing Java method: " + name)
    start = JAVA.index("{", match.end())
    # Count only real braces, not comments/string literals.
    pattern = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|[{}]', re.S)
    depth = 0
    for token in pattern.finditer(JAVA, start):
        if token.group() == "{":
            depth += 1
        elif token.group() == "}":
            depth -= 1
            if depth == 0:
                return JAVA[match.start():token.end()]
    raise SystemExit("Unbalanced Java method: " + name)


def rust_native(name):
    marker = "fn Java_dev_agentrescue_mobile_RescueActivity_" + name
    start = RUST.index(marker)
    following = RUST.find("#[unsafe(no_mangle)]", start)
    return RUST[start:following if following >= 0 else len(RUST)]


# The only cross-JNI payload is the exact session/request identity.
for name in ("nativeRunPrivateCheckout", "nativePrivateCheckoutResult"):
    require(contains(JAVA, f"private native void {name}(long session,long requestId);"),
            name + " Java ABI")
    signature = rust_native(name).split("{", 1)[0]
    require(contains(signature, "session: jlong", "request: jlong") and "->" not in signature
            and len(re.findall(r":\s*jlong\b", signature)) == 2,
            name + " Rust token-only ABI")

begin = java_method("beginPrivateCheckout")
require(contains(begin, "!authForeground", "checkoutPendingScreen(displayedTitle)",
                 "requestId<=lastCheckoutRequest", "requestId<=0"), "foreground fresh pending launch")
require(ordered(begin, "storageWorkPending()", "networkWorkPending()", "checkoutWorker.begin(",
                "PublicTreeGate.reserveNetwork(ticket)", "checkoutWorker.dispatch(", "launchCheckoutWorker("),
        "checkout/shared reservation before worker launch")
require(contains(begin, "postCheckoutUnavailable(", "CheckoutWorkerPolicy.finish(ticket)",
                 "PublicTreeGate.releaseNetwork(ticket)", "postCheckoutFinished(ticket)"),
        "bounded launch failures settle exact token")

worker = java_method("launchCheckoutWorker")
require(ordered(worker, "CheckoutWorkerPolicy.claimNativeRun(ticket)",
                "nativeRunPrivateCheckout(ticket.session,ticket.request)", "finally",
                "CheckoutWorkerPolicy.finish(ticket)", "PublicTreeGate.releaseNetwork(ticket)",
                "finishPrivateCheckout(ticket)"), "one claim before JNI and release before callback")
require(not any(needle in worker for needle in
                ("openOutputStream", "getFilesDir", "getContentResolver", "nativeFetchAuthenticatedGit")),
        "worker has no Java write/destination/credential route")

finished = java_method("finishPrivateCheckout")
require(ordered(finished, "checkoutWorker.complete(ticket,session,lastCheckoutRequest,checkoutGeneration,",
                "authForeground", "checkoutPendingScreen(displayedTitle)", "if(deliver)",
                "nativePrivateCheckoutResult(ticket.session,ticket.request)"),
        "foreground exact completion before callback")
unavailable = java_method("postCheckoutUnavailable")
require(contains(unavailable, "session==owner", "request==lastCheckoutRequest",
                 "generation==checkoutGeneration", "authForeground", "checkoutPendingScreen(displayedTitle)",
                 "nativePrivateCheckoutResult(owner,request)") and "nativeRunPrivateCheckout" not in unavailable,
        "unavailable result settles only exact current token without dispatch")
discard = java_method("discardPrivateCheckout")
require(ordered(discard, "++checkoutGeneration", "checkoutWorker.cancel(ticket)",
                "CheckoutWorkerPolicy.CancelResult.BEFORE_DISPATCH", "PublicTreeGate.releaseNetwork(ticket)"),
        "generation invalidation and release only before dispatch")

for gate in ("networkWorkPending", "storageWorkPending"):
    require(contains(java_method(gate), "checkoutWorker.busy()", "CheckoutWorkerPolicy.workerBusy()"),
            gate + " checkout exclusion")
for method in ("readMarkdownResult", "readGitIndexResult"):
    require(ordered(java_method(method), "CheckoutWorkerPolicy.workerBusy()",
                    "PublicTreeGate.reserveNetwork(readAttempt)", "new Thread(",
                    "PublicTreeGate.releaseNetwork(readAttempt)"), method + " returning picker exclusion")
require(ordered(java_method("writeMarkdownResult"), "CheckoutWorkerPolicy.workerBusy()",
                "MarkdownExportPolicy.reserveWrite(ticket)", "nativeApprovedMarkdown("),
        "old export cannot overlap checkout")
require(ordered(java_method("readVaultSourceResult"), "CheckoutWorkerPolicy.workerBusy()",
                "vaultWorkerBusy.compareAndSet(false,true)", "launchVaultWorker("),
        "old vault picker cannot overlap checkout")
require(ordered(java_method("clearTransientLifecycleState"), "discardPrivateCheckout()", "root.removeAllViews()"),
        "lifecycle invalidation before transient detachment")
require(ordered(java_method("onPause"), "authForeground=false", "clearTransientLifecycleState()"),
        "pause closes foreground before invalidation")
require(ordered(java_method("onConfigurationChanged"), "clearTransientLifecycleState()", "nativeConfiguration("),
        "config invalidation before redraw")
require(ordered(java_method("onDestroy"), "discardPrivateCheckout()", "checkoutWorker.destroy()", "nativeDestroy("),
        "destroy retires Java owner before Rust session")
require(ordered(java_method("onBackPressed"), "discardPrivateCheckout()", "nativeBack("),
        "Back invalidates old delivery")

# Rust registers typed work before rendering the exact pending screen, then
# launches Java once. A render exception must not start a worker.
action = rust_native("nativeAction")
require(ordered(action, "Command::ConfirmCheckoutPublication", "s.controller.execute(command,value)",
                "registry.cancel(NoteWorkerToken{session,request:id})", "r.register(NoteWorkerToken{session,request:id},work)",
                "render(env,&activity,s)", 'jni_str!("discardPrivateCheckout")',
                'jni_str!("beginPrivateCheckout")', 'jni_sig!("(J)V")', "JValue::Long(id)"),
        "typed registration and old token retirement before render/launch")
require(contains(action, "if let Err(error)=render(env,&activity,s)",
                 "CheckoutOutcome::NotStarted"), "render failure retires before launch")
rust_worker = rust_native("nativeRunPrivateCheckout")
require(ordered(rust_worker, "NoteWorkerToken{session,request}", "r.claim(token)",
                "work.run()", "r.finish(token,outcome)"), "Rust claims sealed work and settles exact token")
rust_result = rust_native("nativePrivateCheckoutResult")
require(ordered(rust_result, "NoteWorkerToken{session,request}", "r.take(token)",
                "r.cancel(token)", "s.controller.checkout_pending==Some(request)",
                "s.controller.finish_checkout_publication(request,outcome)", "render(env,&activity,s)"),
        "Rust result authority exact current pending token")
for method in ("nativeResume", "nativeConfiguration"):
    require(ordered(rust_native(method), "s.controller.checkout_pending", "registry.cancel(NoteWorkerToken",
                    "s.controller.discard_checkout_review()", "render(env,&activity,s)"),
            method + " retires native review before redraw")
require(ordered(rust_native("nativeDestroy"), "CHECKOUT_WORKER.lock()", "registry.discard_session(session)"),
        "destroy retires native session registry")
print(f"Checkout bridge source contract: {checked} cases passed")
