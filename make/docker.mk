.PHONY: docker-build docker-push docker-build-dev docker-build-release \
	docker-push-dev-hub docker-push-dev-ghcr docker-push-dev-ghcr-personal \
	docker-push-dev-ghcr-itc docker-push-release-hub docker-push-release-ghcr \
	docker-push-release-ghcr-personal docker-push-release-ghcr-itc \
	docker-tag-latest docker-push-latest-hub docker-push-latest-ghcr \
	docker-push-latest-ghcr-personal docker-push-latest-ghcr-itc

DOCKERFILE ?= docker/Dockerfile
DOCKER_IMAGE ?= interquota-mcp
HUB_IMAGE ?= interchouette/interquota-mcp
GHCR_PERSONAL_IMAGE ?= ghcr.io/groussac/interquota-mcp
GHCR_WORKER_IMAGE ?= ghcr.io/interchouette/interquota-mcp
GHCR_ORG_IMAGE ?= ghcr.io/interchouette-itc/interquota-mcp
IMAGE_TAG ?= $(shell $(MAKE) -s version)
DOCKER_BUILDKIT ?= 1

docker-build:
	DOCKER_BUILDKIT=$(DOCKER_BUILDKIT) docker build --pull -f $(DOCKERFILE) -t $(DOCKER_IMAGE) .

docker-push:
	docker push $(DOCKER_IMAGE)

docker-build-dev:
	DOCKER_BUILDKIT=$(DOCKER_BUILDKIT) docker build --pull -f $(DOCKERFILE) \
		-t $(HUB_IMAGE):dev \
		-t $(GHCR_PERSONAL_IMAGE):dev \
		-t $(GHCR_WORKER_IMAGE):dev \
		-t $(GHCR_ORG_IMAGE):dev \
		.

docker-build-release:
	DOCKER_BUILDKIT=$(DOCKER_BUILDKIT) docker build --pull -f $(DOCKERFILE) \
		-t $(HUB_IMAGE):$(IMAGE_TAG) \
		-t $(GHCR_PERSONAL_IMAGE):$(IMAGE_TAG) \
		-t $(GHCR_WORKER_IMAGE):$(IMAGE_TAG) \
		-t $(GHCR_ORG_IMAGE):$(IMAGE_TAG) \
		.

docker-push-dev-hub:
	docker push $(HUB_IMAGE):dev

docker-push-dev-ghcr:
	docker push $(GHCR_ORG_IMAGE):dev

docker-push-dev-ghcr-personal:
	docker push $(GHCR_PERSONAL_IMAGE):dev

docker-push-dev-ghcr-itc:
	docker push $(GHCR_WORKER_IMAGE):dev
	docker push $(GHCR_ORG_IMAGE):dev

docker-push-release-hub:
	docker push $(HUB_IMAGE):$(IMAGE_TAG)

docker-push-release-ghcr:
	docker push $(GHCR_ORG_IMAGE):$(IMAGE_TAG)

docker-push-release-ghcr-personal:
	docker push $(GHCR_PERSONAL_IMAGE):$(IMAGE_TAG)

docker-push-release-ghcr-itc:
	docker push $(GHCR_WORKER_IMAGE):$(IMAGE_TAG)
	docker push $(GHCR_ORG_IMAGE):$(IMAGE_TAG)

docker-tag-latest:
	docker tag $(HUB_IMAGE):$(IMAGE_TAG) $(HUB_IMAGE):latest
	docker tag $(GHCR_PERSONAL_IMAGE):$(IMAGE_TAG) $(GHCR_PERSONAL_IMAGE):latest
	docker tag $(GHCR_WORKER_IMAGE):$(IMAGE_TAG) $(GHCR_WORKER_IMAGE):latest
	docker tag $(GHCR_ORG_IMAGE):$(IMAGE_TAG) $(GHCR_ORG_IMAGE):latest

docker-push-latest-hub:
	docker push $(HUB_IMAGE):latest

docker-push-latest-ghcr:
	docker push $(GHCR_ORG_IMAGE):latest

docker-push-latest-ghcr-personal:
	docker push $(GHCR_PERSONAL_IMAGE):latest

docker-push-latest-ghcr-itc:
	docker push $(GHCR_WORKER_IMAGE):latest
	docker push $(GHCR_ORG_IMAGE):latest
