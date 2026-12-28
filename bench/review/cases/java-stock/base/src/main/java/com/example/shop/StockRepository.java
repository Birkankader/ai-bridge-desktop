package com.example.shop;

import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Modifying;
import org.springframework.data.jpa.repository.Query;

public interface StockRepository extends JpaRepository<StockItem, Long> {
    /** Puts returned pieces back in one statement, so two returns at once are both counted. */
    @Modifying
    @Query("update StockItem s set s.onHand = s.onHand + :pieces where s.productId = :productId")
    int putBack(Long productId, int pieces);
}
