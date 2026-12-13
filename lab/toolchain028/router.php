<?php
// This server is loopback only. Do not expose project files through the PHP development server.
if (getenv('DATABASE_URL') || $_SERVER['REMOTE_ADDR']!=='127.0.0.1' || $_SERVER['HTTP_HOST']!=='127.0.0.1:18285') {
    http_response_code(403);exit;
}
$path=parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
if ($path==='/jsonrpc.php' && $_SERVER['REQUEST_METHOD']==='POST') return false;
if ($path==='/healthcheck.php' || $path==='/favicon.ico' || preg_match('#^/assets/[a-zA-Z0-9_./-]+$#D',$path) && !str_contains($path,'..')) return false;
if (($path==='/' || $path==='/index.php') && $_SERVER['REQUEST_METHOD']==='GET' &&
    ($_GET['controller']??'')==='BoardViewController' && ($_GET['action']??'')==='readonly') return false;
http_response_code(404);
