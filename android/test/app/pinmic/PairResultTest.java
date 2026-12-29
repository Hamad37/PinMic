package app.pinmic;

/** Runs on a desktop JVM, independent of Android hardware and the microphone. */
public final class PairResultTest {
    public static void main(String[] args) {
        for (long value : new long[]{0xB400007E12345678L, 0x8000000012345678L,
                0x00007F3312345678L, 0x00000000F0001000L, 0x12345678L}) {
            if (PairResult.session(value) != value)
                throw new AssertionError("Lost or modified a valid native handle");
        }
        for (long value : new long[]{0, -1, -2, -3}) {
            if (PairResult.session(value) != 0)
                throw new AssertionError("Treated an error as a pointer");
        }
        if (!PairResult.error(-1).startsWith("No reply") ||
            !PairResult.error(-2).contains("code") ||
            !PairResult.error(-3).startsWith("Network error"))
            throw new AssertionError("Wrong pairing message");
        System.out.println("PASS: tagged and ordinary session handles, null, and JNI error codes");
    }
}
