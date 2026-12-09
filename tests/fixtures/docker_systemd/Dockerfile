ARG BASE
FROM ${BASE}
# Keep apt's lists and downloaded .debs (docker-clean would delete them): the workload scenario purges
# openssh-server and lets Helix reinstall that exact version without a network.
RUN rm -f /etc/apt/apt.conf.d/docker-clean && apt-get update && apt-get install -y --no-install-recommends systemd systemd-sysv dbus openssh-server python3 iproute2 util-linux mawk ca-certificates && mkdir -p /root/.ssh
COPY authorized_keys /root/.ssh/authorized_keys
RUN chmod 700 /root/.ssh && chmod 600 /root/.ssh/authorized_keys && ssh-keygen -A
COPY helix /usr/local/bin/helix
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
