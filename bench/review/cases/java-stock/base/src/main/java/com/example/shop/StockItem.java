package com.example.shop;

import jakarta.persistence.Entity;
import jakarta.persistence.Id;

/** How many pieces of a product are on the shelf. One row a product; several app servers write it. */
@Entity
public class StockItem {
    @Id
    private Long productId;
    private int onHand;

    protected StockItem() {
    }

    public StockItem(Long productId, int onHand) {
        this.productId = productId;
        this.onHand = onHand;
    }

    public Long getProductId() {
        return productId;
    }

    public int getOnHand() {
        return onHand;
    }

    public void setOnHand(int onHand) {
        this.onHand = onHand;
    }
}
