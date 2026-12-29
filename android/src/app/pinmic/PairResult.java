package app.pinmic;

/** Mirrors the three explicit failure codes returned by src/android.rs. */
final class PairResult {
    private PairResult() {}

    static final long NO_REPLY = -1;
    static final long BAD_CODE = -2;
    static final long NETWORK = -3;

    static long session(long result) {
        // Android ARM64 heap tags can set the high bit of a valid JNI handle.
        // Return every bit unchanged. Never test the sign or strip the tag.
        if (result == NO_REPLY || result == BAD_CODE || result == NETWORK) return 0;
        return result;
    }

    static String error(long result) {
        if (result == BAD_CODE) return "The code didn’t match. Check all eight digits.";
        if (result == NO_REPLY) return "No reply. Check the PC address, Wi-Fi and Windows firewall.";
        if (result == NETWORK) return "Network error. Check the PC address, Wi-Fi and any VPN.";
        return "Couldn’t start a microphone session. Reopen PinMic and try again.";
    }
}
