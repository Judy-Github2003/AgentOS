<?php
// CLI bootstrap, new synthetic instance only. Never accept a database or service URL.
if (PHP_SAPI !== 'cli' || getenv('DATABASE_URL')) exit(2);
$lab = getenv('LOCALAPPDATA').'/AgentOS-Discovery-Lab/integration-028';
$root = $lab.'/kanboard-1.2.58';
if (file_exists($lab.'/lab.auth') || file_exists($root.'/data/db.sqlite')) exit("Existing instance, stop.\n");
chdir($root);
require $root.'/app/common.php';
use Kanboard\Core\Security\Role;
$admin=$container['userModel'];
$admin->update(['id'=>1,'password'=>bin2hex(random_bytes(24))]);
$pw=bin2hex(random_bytes(24));
$user=$admin->create(['username'=>'lab_member','password'=>$pw,'role'=>Role::APP_USER]);
$id=$container['projectModel']->create(['name'=>'AgentOS Synthetic Queue','identifier'=>'AGENTOS028'],1,true);
if ($id!=1 || !$user || !$container['projectUserRoleModel']->addUser($id,$user,Role::PROJECT_MEMBER)) throw new Exception('Failed setup');
if (!$container['projectModel']->enablePublicAccess($id)) throw new Exception('Board view disabled');
$project=$container['projectModel']->getById($id);
file_put_contents($lab.'/lab.auth',base64_encode("lab_member:".$pw),LOCK_EX);
file_put_contents($lab.'/browser/board.url','http://127.0.0.1:18285/index.php?controller=BoardViewController&action=readonly&token='.$project['token']);
echo "Created isolated project 1 and project member.\n";
