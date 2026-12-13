FROM tsl0922/ttyd:1.7.7 AS terminal
FROM oven/bun:1.4.5
COPY --from=terminal /usr/bin/ttyd /usr/local/bin/ttyd
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --production --frozen-lockfile && mkdir /state && chown bun:bun /state
COPY src ./src
USER bun
ENV CONSIGNAS_BROWSER=1 XDG_STATE_HOME=/state
ENTRYPOINT ["ttyd", "-i", "lo", "-p", "7681", "-W", "-O", "-H", "X-Terminal-Session", "-t", "titleFixed=Consignas", "-t", "disableReconnect=true", "bun", "src/index.ts"]
