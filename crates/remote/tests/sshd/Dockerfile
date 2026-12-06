# A throwaway SSH server for the integration tests (ABSINTHE_TEST_SSHD): user `dev`, password `dev`, on 127.0.0.1 only.
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server bash git inotify-tools ripgrep ca-certificates \
    && rm -rf /var/lib/apt/lists/* && mkdir -p /run/sshd \
    && useradd -m -s /bin/bash dev && echo 'dev:dev' | chpasswd
EXPOSE 22
CMD ["/usr/sbin/sshd", "-D", "-e"]
