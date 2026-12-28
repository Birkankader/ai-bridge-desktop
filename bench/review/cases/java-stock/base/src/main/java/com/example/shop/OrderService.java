package com.example.shop;

import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class OrderService {
    private final OrderRepository orders;

    public OrderService(OrderRepository orders) {
        this.orders = orders;
    }

    /** Places an order. The pieces were checked to be 1 or more by the controller. */
    @Transactional
    public CustomerOrder place(Long customerId, Long productId, int pieces) {
        return orders.save(new CustomerOrder(customerId, productId, pieces));
    }
}
