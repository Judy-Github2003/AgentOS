<?php
// Administrator-side fixture provisioning. Use only inside the dedicated P1 container.
if (PHP_SAPI !== 'cli' || getenv('DOLI_DB_NAME') !== 'dolip1' || getenv('DOLI_URL_ROOT') !== 'http://127.0.0.1:18181') {
    exit(2);
}
require '/var/www/html/master.inc.php';
require_once DOL_DOCUMENT_ROOT.'/core/lib/admin.lib.php';
require_once DOL_DOCUMENT_ROOT.'/user/class/user.class.php';
require_once DOL_DOCUMENT_ROOT.'/societe/class/societe.class.php';
require_once DOL_DOCUMENT_ROOT.'/product/class/product.class.php';
require_once DOL_DOCUMENT_ROOT.'/fourn/class/fournisseur.product.class.php';

function checked($value, $label) {
    if ($value < 0) {
        throw new RuntimeException("Provisioning failed: ".$label);
    }
}
$accounts = json_decode(stream_get_contents(STDIN), true, 32, JSON_THROW_ON_ERROR);
$user = new User($db);
if ($user->fetch(0, 'p1admin') <= 0 || !$user->admin) {
    throw new RuntimeException('Lab administrator is unavailable');
}
$user->getrights();
foreach (['modSociete', 'modProduct', 'modApi', 'modSupplierOrder'] as $module) {
    checked(activateModule($module), $module);
}
$basic = [121, 262, 31, 33, 35, 1152, 1181, 1182];
foreach ($accounts as $role => $creds) {
    if (!in_array($role, ['blind', 'reader', 'buyer', 'approver'], true)) { throw new RuntimeException('Invalid role'); }
    $u = new User($db);
    if ($u->fetch(0, 'p1'.$role) <= 0) {
        $u = new User($db);
        $u->login = 'p1'.$role;
        $u->lastname = 'P1 '.ucfirst($role);
        $u->admin = 0;
        $u->entity = 1;
        $u->statut = 1;
        checked($u->create($user), 'create '.$role);
    }
    if ($u->admin) { throw new RuntimeException('Unexpected administrator account'); }
    $u->api_key = $creds['key'] ?? '';
    checked($u->update($user), 'update '.$role);
    checked($u->setPassword($user, $creds['password']), 'password '.$role);
    $allow = $basic;
    if ($role !== 'reader') { $allow = array_merge($allow, [1153, 1183]); }
    if ($role === 'approver' || $role === 'blind') { $allow = array_merge($allow, [1154, 1155, 1184, 1185]); }
    foreach ($allow as $permission) { checked($u->addrights($permission), 'permission '.$permission); }
}
$vendor = new Societe($db);
if ($vendor->fetch(0, 'Juniper P1 Components') <= 0) {
    $vendor = new Societe($db);
    $vendor->name = 'Juniper P1 Components';
    $vendor->fournisseur = 1;
    $vendor->client = 0;
    $vendor->code_fournisseur = 'P1-SUP-JUNIPER';
    $vendor->status = 1;
    checked($vendor->create($user), 'synthetic supplier');
}
$part = new Product($db);
if ($part->fetch(0, 'P1-ALDER-12') <= 0) {
    $part = new Product($db);
    $part->ref = 'P1-ALDER-12';
    $part->label = 'Alder Calibration Sleeve';
    $part->type = 0;
    $part->status = 1;
    $part->status_buy = 1;
    $part->tva_tx = 0;
    checked($part->create($user), 'synthetic product');
}
$price = new ProductFournisseur($db);
if ($price->fetch($part->id) <= 0) { throw new RuntimeException('P1 fixture missing'); }
checked($price->update_buyprice(1, 18.75, $user, 'HT', $vendor, 0, 'JUN-P1-12', 0), 'supplier price');
print("Dedicated fixture and business roles ready\n");
