package app.pinmic;

/**
 * One foreground session. A connection is always closed before another can start.
 * The foreground service owns the remembered pairing and cancellation flag.
 */
final class SessionLoop {
    static final long LIMIT_MS = 120_000;
    static final long STABLE_MS = 10_000;
    static final String EXPIRED = "Couldn’t reconnect in two minutes. Tap Start to try again.";
    static final String CODE_CHANGED = "The PC code changed. Enter the code shown in PinMic on Windows.";
    enum Loss { NETWORK, RECORDER, STOPPED }
    interface Host {
        long now();
        boolean cancelled();
        long connect(int ip, int pin);
        Loss transmit(long handle);
        void close(long handle);
        void retrying(Loss reason, int attempt, long delayMs);
        void pause(long delayMs) throws InterruptedException;
    }
    static long delay(int attempt) {
        return Math.min(8000L, 500L << Math.min(4, attempt - 1));
    }
    static String run(Host h, int ip, int pin) throws InterruptedException {
        int attempts = 0;
        long deadline = 0;
        Loss reason = Loss.NETWORK;
        while (!h.cancelled()) {
            if (attempts > 0) {
                long wait = delay(attempts);
                if (h.now() + wait >= deadline) return EXPIRED;
                h.retrying(reason,attempts,wait);
                h.pause(wait);
                if (h.cancelled()) return "";
                if (h.now() >= deadline) return EXPIRED;
            }
            long result = h.connect(ip,pin);
            long handle = PairResult.session(result);
            if (handle == 0) {
                if (h.cancelled()) return "";
                if (attempts == 0) {
                    // A saved PC may still be starting when the launcher is tapped.
                    // Keep manual first-time pairing errors immediate.
                    if (pin >= 0 || (result != PairResult.NO_REPLY && result != PairResult.NETWORK))
                        return PairResult.error(result);
                    deadline = h.now() + LIMIT_MS;
                }
                if (result == PairResult.BAD_CODE) return CODE_CHANGED;
                if (result != PairResult.NO_REPLY && result != PairResult.NETWORK)
                    return PairResult.error(result);
                reason = Loss.NETWORK;
                attempts++;
                continue;
            }
            long start = h.now();
            try {
                if (h.cancelled()) return "";
                if (attempts > 0 && start >= deadline) return EXPIRED;
                reason = h.transmit(handle);
            } finally {
                h.close(handle);
            }
            if (h.cancelled() || reason == Loss.STOPPED) return "";
            long now = h.now();
            // Don't reset the retry budget for repeatedly flapping connections.
            if (attempts == 0 || now - start >= STABLE_MS) {
                attempts = 0;
                deadline = now + LIMIT_MS;
            }
            attempts++;
        }
        return "";
    }
    private SessionLoop() {}
}
