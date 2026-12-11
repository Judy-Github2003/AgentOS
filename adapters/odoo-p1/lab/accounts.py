"""Emit a one-shot Odoo shell bootstrap into the caller's private pipe."""
import json
import sys
from pathlib import Path

root = Path(sys.argv[1])
profiles = {role: json.loads((root / (role + ".json")).read_text())
            for role in ("admin", "reader", "buyer", "approver")}
print("profiles = " + repr(profiles))
print("""
assert env.cr.dbname == 'agentos_p1'
admin = env.ref('base.user_admin')
admin.write(profiles['admin'])
users = env['res.users'].sudo().with_context(no_reset_password=True, mail_create_nosubscribe=True)
internal = env.ref('base.group_user')
purchase_user = env.ref('purchase.group_purchase_user')
manager = env.ref('purchase.group_purchase_manager')
reader = env['res.groups'].search([('name','=','AgentOS P1 Procurement Reader')],limit=1)
if not reader:
    reader = env['res.groups'].create({'name':'AgentOS P1 Procurement Reader'})
for model in ('purchase.order','purchase.order.line','account.tax'):
    acl = env['ir.model.access']
    target = env['ir.model']._get(model)
    if not acl.search_count([('model_id','=',target.id),('group_id','=',reader.id)]):
        acl.create({'name':'AgentOS P1 read ' + model,'group_id':reader.id,'model_id':target.id,'perm_read':True,'perm_write':False,'perm_create':False,'perm_unlink':False})
for role in ('reader','buyer','approver'):
    groups = [internal.id,reader.id] if role == 'reader' else [internal.id, (manager if role == 'approver' else purchase_user).id,env.ref('base.group_partner_manager').id,env.ref('product.group_product_manager').id]
    vals = {**profiles[role], 'name':'AgentOS P1 ' + role, 'group_ids': [(6,0,groups)]}
    record = users.search([('login','=',vals['login'])])
    if record:
        record.write(vals)
    else:
        users.create(vals)
company = env.company
if not company.country_id:
    company.country_id = env.ref('base.us')
tax = env['account.tax'].search([('name','=','AgentOS P1 Purchase 15%'),('company_id','=',company.id),('type_tax_use','=','purchase')])
if not tax:
    group = env['account.tax.group'].search([('company_id','=',company.id)],limit=1)
    if not group:
        group = env['account.tax.group'].create({'name':'AgentOS P1 Group','country_id':company.country_id.id,'company_id':company.id})
    tax = env['account.tax'].create({'name':'AgentOS P1 Purchase 15%', 'amount':15.0,'amount_type':'percent','type_tax_use':'purchase','tax_group_id':group.id,'company_id':company.id})
assert len(tax) == 1 and tax.amount == 15
env.cr.commit()
print('P1_ACCOUNTS_READY')
""")
