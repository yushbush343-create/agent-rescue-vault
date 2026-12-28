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
    /** The native renderer may display private titles, paths, bodies or receipt metadata. */
    static boolean secureWindow(String title) {
        if(relayEnrollmentReviewScreen(title))return true;
        if(title==null)return false;
        switch(title){
            case "Sync readiness": case "Memory": case "Git conflict snapshot": case "Git tree result":
            case "Provider readiness": case "Register disconnected provider agent": case "Agents":
            case "Agent chat": case "Shared task channel": case "Record local chat entry": case "Record task message":
            case "External coordination": case "Import bridge observation": case "Review bridge observation":
            case "Choose provider profile kind": case "Register disconnected provider profile":
            case "Review provider profile removal": case "Backend relay readiness": case "Local relay scope rehearsal":
            case "Select context notes": case "Review exact context": case "Local review approved":
            case "Context preparation history": case "Vault source path": case "Vault source selection":
            case "Review vault source": case "Review Git note request": case "Public Git note retrieval":
            case "Review downloaded Git note": case "Git note review approved": case "Git note import result":
            case "Import with path label": case "Imported notes": case "Read note":
            case "Note relationships": case "Compare copies": case "Choose comparison":
            case "Remove copy": case "Review Markdown": case "Review private note export":
            case "Choose vault association anchor": case "Review vault association": case "Vault association saved":
            case "Reconciliation label": case "Choose reconciliation copies": case "Local reconciliation result":
            case "Choose sync comparison copies": case "Review local sync plan": case "Sync plan receipt":
            case "Sync plan history": case "Review authenticated access": case "Authenticated Git credential entry":
            case "Authenticated Git read": case "Review credentialed Git target":
            case "Review one-time Git read": case "One-time Git credential entry": case "Credentialed Git refs result":
            case "Credentialed Git note review": case "Credentialed Git note reviewed":
            case "Confirm keep private Git note": case "Credentialed Git note kept":
            case "Credentialed Git tree result": case "Replacement commit details":
            case "Review offline replacement": case "Local replacement planned": case "Sync attempt journal":
            case "Review cancel planned attempt": case "Review historical checkout plan":
            case "Confirm isolated checkout publication": case "Private checkout publication pending":
            case "Private checkout publication result": case "Private checkout attempt history":
                return true;
            default:return false;
        }
    }
    /** Transient credentialed review/consent surfaces must disappear on OS
     * lifecycle invalidation, independently of Rust's later replacement render.
     * Durable imported-note readers are not transient credentialed receipts. */
    static boolean transientCredentialedScreen(String title){
        if(title==null)return false;
        switch(title){
            case "Review credentialed Git target": case "Review one-time Git read":
            case "One-time Git credential entry": case "Credentialed Git refs result":
            case "Credentialed Git tree result": case "Credentialed Git note review":
            case "Credentialed Git note reviewed": case "Confirm keep private Git note":
            case "Credentialed Git note kept":
                return true;
            default:return false;
        }
    }
    static boolean historicalCheckoutReview(String title){
        return "Review historical checkout plan".equals(title);
    }
    static boolean checkoutPendingScreen(String title){return "Private checkout publication pending".equals(title);}
    static boolean checkoutPublicationScreen(String title){
        return "Confirm isolated checkout publication".equals(title)||checkoutPendingScreen(title)
                ||"Private checkout publication result".equals(title);
    }
    static boolean checkoutHistoryScreen(String title){return "Private checkout attempt history".equals(title);}
    static boolean detachTransientReview(String title){
        return transientCredentialedScreen(title)||historicalCheckoutReview(title)||"Git tree result".equals(title)
                ||collaborationDraftInput(title)||"Agent chat".equals(title)||"Shared task channel".equals(title)
                ||bridgeObservationScreen(title)
                ||checkoutPublicationScreen(title)||providerProfileInput(title)
                ||"Choose provider profile kind".equals(title)||"Review provider profile removal".equals(title)
                ||backendRelayReadinessScreen(title)||localRelayScopeRehearsalScreen(title)||relayEnrollmentReviewScreen(title);
    }
    static boolean canClearSecureWindow(boolean sameMountedRoot,boolean attached,boolean drawn,String title) {
        return canClearSecureWindow(sameMountedRoot,attached,drawn,title,false);
    }
    static boolean canClearSecureWindow(boolean sameMountedRoot,boolean attached,boolean drawn,String title,
            boolean protectedRoot) {
        return sameMountedRoot&&attached&&drawn&&!protectedRoot&&!secureWindow(title);
    }
    static boolean requiresPrivateBody(int role){return role==6;}
    static boolean canDeliverAuthenticatedStatus(boolean foreground,boolean alive,long owner,long session,
            long request,long latestRequest){
        return foreground&&alive&&owner!=0&&owner==session&&request>0&&request==latestRequest;
    }
    static boolean canDeliverAuthenticatedStatus(boolean foreground,boolean alive,long owner,long session,
            long request,long latestRequest,long postedEpoch,long currentEpoch) {
        return postedEpoch==currentEpoch&&canDeliverAuthenticatedStatus(foreground,alive,owner,session,request,latestRequest);
    }
    static boolean canDispatchMountedAction(boolean foreground,boolean sameRoot,boolean attached,long session) {
        return foreground&&sameRoot&&attached&&session!=0;
    }
    static boolean exactPrivateInput(String title) {
        return "Vault source path".equals(title)||"Import with path label".equals(title)||"Reconciliation label".equals(title)
                ||credentialTargetInput(title)||privateDraftInput(title)||providerProfileInput(title);
    }
    static boolean providerProfileLabelInput(String title){return "Register disconnected provider profile".equals(title);}
    static boolean providerProfileInput(String title){
        return "Register disconnected provider agent".equals(title)||providerProfileLabelInput(title);
    }
    static boolean backendRelayReadinessScreen(String title){return "Backend relay readiness".equals(title);}
    static boolean localRelayScopeRehearsalScreen(String title){return "Local relay scope rehearsal".equals(title);}
    /** No generic field, credential, or retained draft is permitted on these
     * ephemeral relay reviews, even when an optional client is compiled. */
    static boolean relayEnrollmentReviewScreen(String title){
        return "Review backend connection".equals(title)||"Backend catalog observation".equals(title)
                ||"Review backend pairing".equals(title)||"Backend pairing observation".equals(title)
                ||"Review paired catalog read".equals(title)
                ||"Choose backend enrollment metadata".equals(title)
                ||"Verify backend fingerprint".equals(title)||"Enter one-time pairing code".equals(title);
    }
    static boolean ordinaryInputAllowed(String screen,String field,boolean numeric,boolean multiline){
        if(relayEnrollmentReviewScreen(screen)||backendRelayReadinessScreen(screen)||localRelayScopeRehearsalScreen(screen)||"Provider readiness".equals(screen)||"Choose provider profile kind".equals(screen)
                ||"Review provider profile removal".equals(screen))return false;
        if(bridgeObservationScreen(screen))return bridgeObservationDraft(screen)&&"Observation metadata".equals(field)&&!numeric&&multiline;
        if(collaborationDraftInput(screen))return "Message".equals(field)&&!numeric&&multiline;
        if("Agent chat".equals(screen)||"Shared task channel".equals(screen))return false;
        if(providerProfileLabelInput(screen))return "Profile label".equals(field)&&!numeric&&!multiline;
        if(providerProfileInput(screen))return "Agent display name".equals(field)&&!numeric&&!multiline;
        return true;
    }
    static boolean credentialTargetInput(String title){return "Review credentialed Git target".equals(title);}
    static boolean collaborationDraftInput(String title){
        return "Record local chat entry".equals(title)||"Record task message".equals(title);
    }
    static boolean bridgeObservationDraft(String title){return "Import bridge observation".equals(title);}
    static boolean bridgeObservationScreen(String title){
        return bridgeObservationDraft(title)||"External coordination".equals(title)||"Review bridge observation".equals(title);
    }
    static boolean privateDraftInput(String title){return "Replacement commit details".equals(title)||collaborationDraftInput(title)||bridgeObservationDraft(title);}
    static boolean offlineReplacementScreen(String title){
        return "Replacement commit details".equals(title)||"Review offline replacement".equals(title)
                ||"Local replacement planned".equals(title)||"Sync attempt journal".equals(title)
                ||"Review cancel planned attempt".equals(title);
    }
    static boolean preserveInputDraft(boolean lifecycleRefresh,boolean sameDestination,String title) {
        // Preserve only an in-memory draft across a configuration/resume redraw;
        // never override a new destination or a normal Rust action's field value.
        return lifecycleRefresh&&sameDestination&&exactPrivateInput(title)&&!credentialTargetInput(title)&&!privateDraftInput(title)&&!providerProfileInput(title);
    }
    static boolean pagedReview(String title) {
        return "Review exact context".equals(title)||"Review vault source".equals(title)
                ||"Review downloaded Git note".equals(title)||"Read note".equals(title)
                ||"Context preparation history".equals(title)||"Review private note export".equals(title)
                ||"Review local sync plan".equals(title)||"Credentialed Git refs result".equals(title)
                ||"Credentialed Git tree result".equals(title)||"Credentialed Git note review".equals(title)||"Review offline replacement".equals(title)
                ||"Sync attempt journal".equals(title)||historicalCheckoutReview(title)||checkoutHistoryScreen(title)
                ||"Provider readiness".equals(title);
    }
    static boolean reviewPageButton(String screen,String button) {
        if("Review exact context".equals(screen)||"Review vault source".equals(screen)||"Review local sync plan".equals(screen)
                ||"Review offline replacement".equals(screen)||"Credentialed Git note review".equals(screen)||historicalCheckoutReview(screen))
            return "Next review page".equals(button)||"Previous review page".equals(button);
        if("Review downloaded Git note".equals(screen))
            return "Next note page".equals(button)||"Previous note page".equals(button);
        if("Read note".equals(screen))
            return "Next text page".equals(button)||"Previous text page".equals(button);
        if("Context preparation history".equals(screen))
            return "Next receipts".equals(button)||"Previous receipts".equals(button);
        if("Review private note export".equals(screen))
            return "Next export page".equals(button)||"Previous export page".equals(button);
        if("Credentialed Git refs result".equals(screen))
            return "Next branches".equals(button)||"Previous branches".equals(button);
        if("Credentialed Git tree result".equals(screen))
            return "Next paths".equals(button)||"Previous paths".equals(button);
        if("Sync attempt journal".equals(screen)||checkoutHistoryScreen(screen))
            return "Next attempts".equals(button)||"Previous attempts".equals(button);
        if("Provider readiness".equals(screen))
            return "Next profiles".equals(button)||"Previous profiles".equals(button);
        return false;
    }
    static boolean reviewPageAnchor(String screen,String text,int role) {
        if(text==null)return false;
        if("Review exact context".equals(screen)||"Review vault source".equals(screen))
            return role==2&&text.matches("Page [1-9][0-9]* of [1-9][0-9]*");
        if("Review downloaded Git note".equals(screen))
            return role==2&&text.matches("Note page [1-9][0-9]* of [1-9][0-9]*");
        if("Read note".equals(screen))
            return role==1&&text.matches("Copy [1-9][0-9]* · Page [1-9][0-9]* of [1-9][0-9]*");
        if("Context preparation history".equals(screen))
            return role==1&&text.matches("Page [1-9][0-9]* of [1-9][0-9]*");
        if("Review private note export".equals(screen)||"Review local sync plan".equals(screen))
            return role==2&&text.matches("Review page [1-9][0-9]* of [1-9][0-9]*");
        if("Credentialed Git refs result".equals(screen))
            return role==1&&text.matches("Branches page [1-9][0-9]* of [1-9][0-9]*");
        if("Credentialed Git tree result".equals(screen))
            return role==2&&text.matches("Markdown paths page [1-9][0-9]* of [1-9][0-9]*");
        // Review/journal counters may be a heading or secondary metadata.
        // Exact role 1/2 only: body role 6 never becomes a navigation anchor.
        if("Review offline replacement".equals(screen))
            return (role==1||role==2)&&text.matches("Review page [1-9][0-9]* of [1-9][0-9]*");
        if("Credentialed Git note review".equals(screen))
            return role==1&&text.matches("Review page [1-9][0-9]* of [1-9][0-9]*");
        if(historicalCheckoutReview(screen))
            return role==2&&text.matches("Review page [1-9][0-9]* of [1-9][0-9]*");
        if("Sync attempt journal".equals(screen))
            return (role==1||role==2)&&text.matches("Attempts page [1-9][0-9]* of [1-9][0-9]*");
        if(checkoutHistoryScreen(screen))
            return role==2&&text.matches("Checkout attempts page [1-9][0-9]* of [1-9][0-9]*");
        if("Provider readiness".equals(screen))
            return role==2&&text.matches("Profiles page [1-9][0-9]* of [1-9][0-9]*");
        return false;
    }
    static boolean jumpReviewPage(boolean pageAction,boolean sameDestination,String oldScreen,String newScreen) {
        // Only an explicit previous/next control can skip repeated metadata.
        // First entry, unrelated navigation and configuration redraw start normally.
        return pageAction&&!sameDestination&&pagedReview(newScreen)&&newScreen.equals(oldScreen);
    }
    static int motionMs(boolean animate, boolean enabled, boolean sameDestination) {
        return animate && enabled && !sameDestination ? 180 : 0;
    }
}
