"""Generated Dolibarr facade. All operations use the shared AgentOS Rust gateway."""
from agentos_p1 import Client


class DolibarrClient(Client):
    def erp_capabilities(self, *, context: dict | None = None):
        """Read the installed ERP version and published tools."""
        arguments = {}
        return self.call('erp.capabilities', arguments, context=context)

    def supplier_search(self, *, query: str, context: dict | None = None):
        """Find a supplier by exact name or code."""
        arguments = {'query': query}
        return self.call('supplier.search', arguments, context=context)

    def supplier_get(self, *, id: int, context: dict | None = None):
        """Read a supplier's business card."""
        arguments = {'id': id}
        return self.call('supplier.get', arguments, context=context)

    def supplier_verify(self, *, id: int, context: dict | None = None):
        """Verify the stored supplier classification."""
        arguments = {'id': id}
        return self.call('supplier.verify', arguments, context=context)

    def product_search(self, *, query: str, context: dict | None = None):
        """Find a purchasable product by exact reference or name."""
        arguments = {'query': query}
        return self.call('product.search', arguments, context=context)

    def product_get(self, *, id: int, context: dict | None = None):
        """Read a purchasable product."""
        arguments = {'id': id}
        return self.call('product.get', arguments, context=context)

    def purchase_order_create_draft(self, *, supplier_id: int, lines: list[dict], context: dict | None = None):
        """Create a supplier-order draft with its lines in one official ERP transaction."""
        arguments = {'supplier_id': supplier_id, 'lines': lines}
        return self.call('purchase_order.create_draft', arguments, context=context)

    def purchase_order_get(self, *, id: int, context: dict | None = None):
        """Read supplier order and line items."""
        arguments = {'id': id}
        return self.call('purchase_order.get', arguments, context=context)

    def purchase_order_verify(self, *, id: int, expected_state: str | None = None, expected_total: float | None = None, context: dict | None = None):
        """Recompute zero-tax line totals and verify optional expected state and amount."""
        arguments = {'id': id}
        if expected_state is not None:
            arguments['expected_state'] = expected_state
        if expected_total is not None:
            arguments['expected_total'] = expected_total
        return self.call('purchase_order.verify', arguments, context=context)

    def purchase_order_confirm(self, *, id: int, context: dict | None = None):
        """Validate and approve a draft purchase order."""
        arguments = {'id': id}
        return self.call('purchase_order.confirm', arguments, context=context)

    def attachment_upload(self, *, order_id: int, name: str, content_base64: str, context: dict | None = None):
        """Upload a named order attachment and read back its bytes."""
        arguments = {'order_id': order_id, 'name': name, 'content_base64': content_base64}
        return self.call('attachment.upload', arguments, context=context)

    def attachment_get(self, *, order_id: int, name: str, context: dict | None = None):
        """Download a named order attachment."""
        arguments = {'order_id': order_id, 'name': name}
        return self.call('attachment.get', arguments, context=context)

    def attachment_verify(self, *, order_id: int, name: str, content_base64: str, context: dict | None = None):
        """Compare a named attachment with the expected bytes."""
        arguments = {'order_id': order_id, 'name': name, 'content_base64': content_base64}
        return self.call('attachment.verify', arguments, context=context)
