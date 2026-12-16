## 42. Phase 4: remote compute (v0.3)

1. **`tpms-worker` :** a static binary and a Docker image that runs the same pipeline behind the `ComputeBackend` protocol. Workers dial out to a relay or to the client, which avoids NAT and open-port problems.

2. **Protocol:** `tonic` gRPC with `zstd` compression, over QUIC or WebSocket. Send field ASTs and parameters out; receive control-point arrays back (kilobytes, not meshes).

3. **Provider adapters** as separate processes or plugins: SSH ( `russh` ), Docker ( `bollard` ), Kubernetes ( `kube` ), cloud GPU rental APIs ( `reqwest` ), and bring-yourown-server. Treat Colab and Kaggle as a community adapter only, because of session limits and terms of service.

4. **Reliability:** idempotent, content-addressed jobs; chunk-level retry; heartbeat and reconnect; resume without recomputing finished chunks.

5. **Security:** mutual TLS or token auth, no inbound ports on the user's machine, and an explicit consent prompt before any data leaves it.

6. **UI:** a provider manager (add, test, benchmark, set priority), per-job placement (local, remote, auto), and cost and time estimates where the provider reports them.

**Checkpoint:** kill a worker mid-job; the job resumes elsewhere and only unfinished chunks are recomputed.
