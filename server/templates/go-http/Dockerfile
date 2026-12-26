FROM golang:1.26-alpine AS build
WORKDIR /src
COPY go.mod main.go main_test.go ./
RUN go test ./... && CGO_ENABLED=0 go build -trimpath -o /service .

FROM scratch
COPY --from=build /service /service
USER 65532:65532
ENV HOST=0.0.0.0
EXPOSE 8080
ENTRYPOINT ["/service"]
