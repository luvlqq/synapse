FROM node:22-alpine
WORKDIR /app
COPY package.json server.js server.test.js ./
USER node
RUN node --test
ENV HOST=0.0.0.0
EXPOSE 8080
CMD ["node", "server.js"]
