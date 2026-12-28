package com.example.shop;

/** The order cannot be placed or changed; the message is shown to the customer. */
public class OrderRefused extends RuntimeException {
    public OrderRefused(String message) {
        super(message);
    }
}
