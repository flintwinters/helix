ARG BASE
FROM ${BASE}
RUN apt-get update && apt-get install -y --no-install-recommends systemd systemd-sysv dbus openssh-server iproute2 util-linux mawk ca-certificates && rm -rf /var/lib/apt/lists/* && mkdir -p /root/.ssh
COPY authorized_keys /root/.ssh/authorized_keys
RUN chmod 700 /root/.ssh && chmod 600 /root/.ssh/authorized_keys && ssh-keygen -A
COPY helix /usr/local/bin/helix
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
