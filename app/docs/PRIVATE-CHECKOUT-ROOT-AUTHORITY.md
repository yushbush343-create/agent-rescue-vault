# Private checkout root authority

Native callers must supply the trusted application files directory, never the
SAF vault path, an external-storage path, or a user-entered destination. The
core prepares one fixed owner-only mode-0700 child, `.checkout-private`, with
descriptor-relative creation and no-follow open. It holds and rechecks both
directory identities (device/inode and canonical path), rejecting replacement,
mode drift and unexpected leaf types. Existing entries are not overwritten or
chmod'd to make them acceptable. The caller cannot choose the child name.
History uses `PrivateCheckoutRoot::open_existing` rather than preparation: it
never creates, syncs, or modifies the parent, and distinguishes observed absent
child from an unsafe entry, missing app root, or identity failure.

## Android compatibility boundary

[AOSP Android 13 ContextImpl](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android13-release/core/java/android/app/ContextImpl.java)
implements `getFilesDir()` through its private-directory helper, whose creation
mode is 0771 and whose default group is unchanged. The
[AOSP application sandbox documentation](https://source.android.com/docs/security/app-sandbox)
describes app UID isolation and kernel enforcement through Linux UID/GID
privileges. Therefore, the Android-only root permission predicate permits the
exact platform mode 0771 only if the root owner UID, root GID, effective
process UID and effective process GID all match. It rejects a differing group,
world write, alternate group-writable mode or special-mode flags. This does
not loosen Linux host policy, nor the fixed private child mode 0700, nor the
canonical/descriptor identity checks. The platform still decides trust; these
checks are not a general way to authorize arbitrary files or directories.

The Android policy predicate has host unit coverage, but actual Tecno
Spark 10 Pro / Android 13 files-directory UID/GID/mode and SELinux behavior,
descriptor-relative operations, kernel no-replace publication, and directory
fsync remain physical acceptance gates. If the device/vendor layout differs,
fail closed; do not silently fall back to user storage. No claim of
encryption, secure deletion, or defense against a hostile same-UID process.
