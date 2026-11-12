.PHONY: build restart server web test test-server test-web clean

build: server web

restart: web
	@printf "[\e[35m INFO \e[0m] Checking for existing server...\n"
	@echo
	@docker compose down

	@echo
	@printf "[\e[35m INFO \e[0m] Starting server...\n"
	@mkdir -p ./logs
	@echo
	@docker compose up --build --detach

server:
	@printf "\e[31mCompiling server...\e[0m\n"
	@echo

	@cd ./server/ && cargo build --release
	@printf "[\e[32m OK \e[0m] Compiling server done\n"
	@echo

web: web/node_modules
	@printf "\e[31mCompiling website...\e[0m\n"
	@echo

	@cd ./web/ && npm run build
	@printf "[\e[32m OK \e[0m] Compiling website done\n"
	@echo

web/node_modules: ./web/package-lock.json
	@printf "\e[31mInstalling node modules...\e[0m\n"
	@echo
	@cd ./web/ && npm ci

test: test-server test-web

test-server:
	@cd ./server/ && ./test.sh

test-web: web/node_modules
	@cd ./web/ && npm test

clean:
	@printf "\e[31mRemoving logs...\e[0m"
	@rm -rf ./logs/
	@printf "\e[32mDone\e[0m\n"

	@printf "\e[31mRemoving node modules...\e[0m"
	@rm -rf ./web/node_modules/
	@printf "\e[32mDone\e[0m\n"
	@printf "\e[31mRemoving dist files...\e[0m"
	@rm -rf ./web/dist/
	@printf "\e[32mDone\e[0m\n"

	@cd ./server/ && cargo clean
