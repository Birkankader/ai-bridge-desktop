package com.example.shop;

import jakarta.persistence.Entity;
import jakarta.persistence.GeneratedValue;
import jakarta.persistence.Id;

@Entity
public class CustomerOrder {
    @Id
    @GeneratedValue
    private Long id;
    private Long customerId;
    private Long productId;
    private int pieces;
    private boolean cancelled;

    protected CustomerOrder() {
    }

    public CustomerOrder(Long customerId, Long productId, int pieces) {
        this.customerId = customerId;
        this.productId = productId;
        this.pieces = pieces;
    }

    public Long getId() {
        return id;
    }

    public Long getCustomerId() {
        return customerId;
    }

    public Long getProductId() {
        return productId;
    }

    public int getPieces() {
        return pieces;
    }

    public boolean isCancelled() {
        return cancelled;
    }

    public void cancel() {
        this.cancelled = true;
    }
}
