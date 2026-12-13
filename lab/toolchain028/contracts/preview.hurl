POST http://127.0.0.1:{{port}}/preview
Content-Type: application/json
{"operationId":"contract-028","title":"Synthetic queue audit"}
HTTP 200
[Asserts]
jsonpath "$.operationId" == "contract-028"
jsonpath "$.title" == "Synthetic queue audit"
jsonpath "$.action" == "createTask"
jsonpath "$.projectId" == 1
jsonpath "$.requires" == "project_member"
jsonpath "$.effect" == "insert_one_task"
jsonpath "$.willWrite" == false

POST http://127.0.0.1:{{port}}/preview
Content-Type: application/json
{"operationId":"contract-negative-028"}
HTTP 422
[Asserts]
jsonpath "$.error" isString
