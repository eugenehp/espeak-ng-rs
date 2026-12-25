package io.github.eugenehp.espeakng;

/** A failed call: the library's status code and message. */
public class EspeakException extends RuntimeException {
    private final int status;

    EspeakException(int status, String message) {
        super(message);
        this.status = status;
    }

    /** The {@code EspeakRsStatus} code. */
    public int status() {
        return status;
    }
}
