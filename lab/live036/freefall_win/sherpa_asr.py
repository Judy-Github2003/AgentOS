"""Compatibility flag. AgentOS Live does not download local recognition models."""

def is_ready() -> bool:
    return False
