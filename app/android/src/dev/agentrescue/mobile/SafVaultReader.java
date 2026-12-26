package dev.agentrescue.mobile;

import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.provider.DocumentsContract;
import java.io.IOException;
import java.io.InputStream;
import java.util.List;

/** Thin Android binder adapter for a one-shot, read-only ACTION_OPEN_DOCUMENT_TREE result. */
final class SafVaultReader {
    private static final String ID = DocumentsContract.Document.COLUMN_DOCUMENT_ID;
    private static final String NAME = DocumentsContract.Document.COLUMN_DISPLAY_NAME;
    private static final String MIME = DocumentsContract.Document.COLUMN_MIME_TYPE;
    private static final String FLAGS = DocumentsContract.Document.COLUMN_FLAGS;
    private static final String[] ROOT_COLUMNS = {ID, MIME, FLAGS};
    private static final String[] CHILD_COLUMNS = {ID, NAME, MIME, FLAGS};

    private static IOException unavailable() {
        return new IOException("Selected vault or note is unavailable");
    }

    /**
     * Invoke only for the active picker request on a worker thread. Do not retain
     * the returned provider IDs/authority, original URI, or cancellation signal.
     * The caller may present the exact path and reviewed note content and then
     * import through Rust's existing validation, subject to its own stale check.
     */
    static VaultTreePolicy.Result read(Context context, Intent selected,
            String relativePath, CancellationSignal cancel) throws IOException {
        if (context == null || selected == null || cancel == null
                || (selected.getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION) == 0)
            throw unavailable();
        Uri tree = selected.getData();
        try {
            VaultTreePolicy.validateRelativePath(relativePath);
            if (tree == null || !"content".equals(tree.getScheme()) || !DocumentsContract.isTreeUri(tree)
                    || tree.getAuthority() == null || !tree.getAuthority().matches("[A-Za-z0-9_.-]{1,255}")
                    || tree.getQuery() != null || tree.getFragment() != null) throw unavailable();
            // Accept a single bare tree selection, not a nested document URI or
            // additional selection from ClipData.
            List<String> segments = tree.getPathSegments();
            if (segments.size() != 2 || !"tree".equals(segments.get(0))) throw unavailable();
            if (selected.getClipData() != null
                    && (selected.getClipData().getItemCount() != 1
                    || !tree.equals(selected.getClipData().getItemAt(0).getUri()))) throw unavailable();
            String rootId = DocumentsContract.getTreeDocumentId(tree);
            if (rootId == null || rootId.isEmpty() || rootId.length() > 4096
                    || context.checkUriPermission(tree, Process.myPid(), Process.myUid(),
                    Intent.FLAG_GRANT_READ_URI_PERMISSION) != PackageManager.PERMISSION_GRANTED)
                throw unavailable();
            ContentResolver resolver = context.getContentResolver();
            Uri root = DocumentsContract.buildDocumentUriUsingTree(tree, rootId);
            verifyRoot(resolver, root, rootId, cancel);
            VaultTreePolicy.Result result = VaultTreePolicy.read(new TreeProvider(resolver, tree, cancel),
                    tree.getAuthority(), rootId, relativePath);
            verifyRoot(resolver, root, rootId, cancel);
            cancel.throwIfCanceled();
            return result;
        } catch (IOException | RuntimeException denied) {
            throw unavailable();
        }
    }

    private static void verifyRoot(ContentResolver resolver, Uri root, String rootId,
            CancellationSignal cancel) throws IOException {
        cancel.throwIfCanceled();
        try (Cursor rows = resolver.query(root, ROOT_COLUMNS, null, null, null, cancel)) {
            if (rows == null || !rows.moveToNext()
                    || !rootId.equals(rows.getString(rows.getColumnIndexOrThrow(ID)))
                    || !DocumentsContract.Document.MIME_TYPE_DIR.equals(rows.getString(rows.getColumnIndexOrThrow(MIME)))
                    || rows.isNull(rows.getColumnIndexOrThrow(FLAGS))
                    || (rows.getInt(rows.getColumnIndexOrThrow(FLAGS)) & DocumentsContract.Document.FLAG_VIRTUAL_DOCUMENT) != 0
                    || rows.moveToNext()) throw unavailable();
        }
    }

    private static final class TreeProvider implements VaultTreePolicy.Provider {
        final ContentResolver resolver;
        final Uri tree;
        final CancellationSignal cancel;
        TreeProvider(ContentResolver resolver, Uri tree, CancellationSignal cancel) {
            this.resolver = resolver;
            this.tree = tree;
            this.cancel = cancel;
        }
        @Override public VaultTreePolicy.Rows children(String parentId) throws IOException {
            cancel.throwIfCanceled();
            Uri childQuery = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId);
            Cursor cursor = resolver.query(childQuery, CHILD_COLUMNS, null, null, null, cancel);
            if (cursor == null) throw unavailable();
            try {
                final int id = cursor.getColumnIndexOrThrow(ID);
                final int name = cursor.getColumnIndexOrThrow(NAME);
                final int mime = cursor.getColumnIndexOrThrow(MIME);
                final int flags = cursor.getColumnIndexOrThrow(FLAGS);
                return new VaultTreePolicy.Rows() {
                    @Override public VaultTreePolicy.Document next() throws IOException {
                        cancel.throwIfCanceled();
                        if (!cursor.moveToNext()) return null;
                        if (cursor.isNull(flags)) throw unavailable();
                        return new VaultTreePolicy.Document(cursor.getString(id), cursor.getString(name),
                                cursor.getString(mime),
                                (cursor.getInt(flags) & DocumentsContract.Document.FLAG_VIRTUAL_DOCUMENT) != 0);
                    }
                    @Override public void close() { cursor.close(); }
                };
            } catch (RuntimeException failure) {
                cursor.close();
                throw unavailable();
            }
        }
        @Override public InputStream openMarkdown(String documentId) throws IOException {
            cancel.throwIfCanceled();
            Uri document = DocumentsContract.buildDocumentUriUsingTree(tree, documentId);
            ParcelFileDescriptor file = resolver.openFileDescriptor(document, "r", cancel);
            if (file == null) throw unavailable();
            try {
                return new ParcelFileDescriptor.AutoCloseInputStream(file);
            } catch (RuntimeException failure) {
                file.close();
                throw unavailable();
            }
        }
    }

    private SafVaultReader() {}
}
