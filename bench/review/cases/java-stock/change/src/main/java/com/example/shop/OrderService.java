package com.example.shop;

import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class OrderService {
    private final OrderRepository orders;
    private final StockRepository stock;

    public OrderService(OrderRepository orders, StockRepository stock) {
        this.orders = orders;
        this.stock = stock;
    }

    /** Places an order and takes its pieces off the shelf. The pieces were checked to be 1 or more by the controller. */
    @Transactional
    public CustomerOrder place(Long customerId, Long productId, int pieces) {
        StockItem item = stock.findById(productId)
            .orElseThrow(() -> new OrderRefused("This product is not sold here."));
        if (item.getOnHand() < pieces) {
            throw new OrderRefused("Only " + item.getOnHand() + " left.");
        }
        item.setOnHand(item.getOnHand() - pieces);
        stock.save(item);
        return orders.save(new CustomerOrder(customerId, productId, pieces));
    }

    /** Cancels the customer's own order and puts its pieces back. Cancelling twice changes nothing. */
    @Transactional
    public void cancel(Long customerId, Long orderId) {
        CustomerOrder order = orders.findById(orderId)
            .orElseThrow(() -> new OrderRefused("There is no such order."));
        if (order.getCustomerId() != customerId) {
            throw new OrderRefused("There is no such order.");
        }
        if (order.isCancelled()) {
            return;
        }
        order.cancel();
        orders.save(order);
        stock.putBack(order.getProductId(), order.getPieces());
    }
}
