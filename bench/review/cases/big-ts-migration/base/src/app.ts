import type { Db } from "./db.js";
import type { Route } from "./http.js";
import { archiveBooking, listBookings, showBooking } from "./routes/bookings.js";
import { archiveContract, listContracts, showContract } from "./routes/contracts.js";
import { archiveCustomer, listCustomers, showCustomer } from "./routes/customers.js";
import { archiveEmployee, listEmployees, showEmployee } from "./routes/employees.js";
import { archiveInvoice, listInvoices, showInvoice } from "./routes/invoices.js";
import { archiveNote, listNotes, showNote } from "./routes/notes.js";
import { archivePayslip, listPayslips, showPayslip } from "./routes/payslips.js";
import { archiveProduct, listProducts, showProduct } from "./routes/products.js";
import { archiveShipment, listShipments, showShipment } from "./routes/shipments.js";
import { archiveSupplier, listSuppliers, showSupplier } from "./routes/suppliers.js";
import { archiveTicket, listTickets, showTicket } from "./routes/tickets.js";
import { archiveTransfer, listTransfers, showTransfer } from "./routes/transfers.js";
import { archiveVehicle, listVehicles, showVehicle } from "./routes/vehicles.js";
import { archiveWarehouse, listWarehouses, showWarehouse } from "./routes/warehouses.js";

export function routes(db: Db): Record<string, Route> {
  return {
    "GET /bookings": listBookings(db),
    "GET /bookings/:id": showBooking(db),
    "DELETE /bookings/:id": archiveBooking(db),
    "GET /contracts": listContracts(db),
    "GET /contracts/:id": showContract(db),
    "DELETE /contracts/:id": archiveContract(db),
    "GET /customers": listCustomers(db),
    "GET /customers/:id": showCustomer(db),
    "DELETE /customers/:id": archiveCustomer(db),
    "GET /employees": listEmployees(db),
    "GET /employees/:id": showEmployee(db),
    "DELETE /employees/:id": archiveEmployee(db),
    "GET /invoices": listInvoices(db),
    "GET /invoices/:id": showInvoice(db),
    "DELETE /invoices/:id": archiveInvoice(db),
    "GET /notes": listNotes(db),
    "GET /notes/:id": showNote(db),
    "DELETE /notes/:id": archiveNote(db),
    "GET /payslips": listPayslips(db),
    "GET /payslips/:id": showPayslip(db),
    "DELETE /payslips/:id": archivePayslip(db),
    "GET /products": listProducts(db),
    "GET /products/:id": showProduct(db),
    "DELETE /products/:id": archiveProduct(db),
    "GET /shipments": listShipments(db),
    "GET /shipments/:id": showShipment(db),
    "DELETE /shipments/:id": archiveShipment(db),
    "GET /suppliers": listSuppliers(db),
    "GET /suppliers/:id": showSupplier(db),
    "DELETE /suppliers/:id": archiveSupplier(db),
    "GET /tickets": listTickets(db),
    "GET /tickets/:id": showTicket(db),
    "DELETE /tickets/:id": archiveTicket(db),
    "GET /transfers": listTransfers(db),
    "GET /transfers/:id": showTransfer(db),
    "DELETE /transfers/:id": archiveTransfer(db),
    "GET /vehicles": listVehicles(db),
    "GET /vehicles/:id": showVehicle(db),
    "DELETE /vehicles/:id": archiveVehicle(db),
    "GET /warehouses": listWarehouses(db),
    "GET /warehouses/:id": showWarehouse(db),
    "DELETE /warehouses/:id": archiveWarehouse(db),
  };
}
