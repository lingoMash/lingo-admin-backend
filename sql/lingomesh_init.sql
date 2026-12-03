--
-- LingoMesh 空库初始化脚本（由清理后的 lingomesh_admin 快照生成）
-- 结构 / 注释 / 索引 / 约束全量保留；数据仅保留系统基线：
-- 部门、岗位、角色及其菜单/工具授权、菜单、字典、工具、存储配置、
-- admin 用户（仅 super 角色）、默认助手提示词及其版本、默认与知识库 Agent。
-- 知识库、会话消息、记忆、运行记录、上传文件、财务示例数据、
-- 登录日志 / 操作日志等业务数据一律清空。
--
--
-- PostgreSQL database dump
--

\restrict SzapjijeHw6LArji2NUNZgjCNwCdEihhw2xaVZt02edWbDya0Mcn9HfwlyjpPxQ

-- Dumped from database version 16.14 (Debian 16.14-1.pgdg13+1)
-- Dumped by pg_dump version 16.14 (Debian 16.14-1.pgdg13+1)

SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;

-- 尾部追加表先于快照约束清理删除：避免重导入时外键阻塞 sys_user 主键约束
DROP TABLE IF EXISTS public.sys_message CASCADE;
DROP TABLE IF EXISTS public.llm_model CASCADE;

ALTER TABLE IF EXISTS ONLY public.sys_user_role DROP CONSTRAINT IF EXISTS sys_user_role_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_user_role DROP CONSTRAINT IF EXISTS sys_user_role_role_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_user DROP CONSTRAINT IF EXISTS sys_user_post_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_user DROP CONSTRAINT IF EXISTS sys_user_dept_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_tool DROP CONSTRAINT IF EXISTS sys_role_tool_tool_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_tool DROP CONSTRAINT IF EXISTS sys_role_tool_role_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_menu DROP CONSTRAINT IF EXISTS sys_role_menu_role_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_menu DROP CONSTRAINT IF EXISTS sys_role_menu_menu_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_dept DROP CONSTRAINT IF EXISTS sys_role_dept_role_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_dept DROP CONSTRAINT IF EXISTS sys_role_dept_dept_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_menu DROP CONSTRAINT IF EXISTS sys_menu_tool_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_menu DROP CONSTRAINT IF EXISTS sys_menu_pid_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_file DROP CONSTRAINT IF EXISTS sys_file_storage_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_dict_item DROP CONSTRAINT IF EXISTS sys_dict_item_type_id_fkey;
ALTER TABLE IF EXISTS ONLY public.sys_dept DROP CONSTRAINT IF EXISTS sys_dept_pid_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_run_step DROP CONSTRAINT IF EXISTS llm_run_step_run_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_run DROP CONSTRAINT IF EXISTS llm_run_conversation_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_message DROP CONSTRAINT IF EXISTS llm_message_conversation_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_message_attachment DROP CONSTRAINT IF EXISTS llm_message_attachment_message_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_message_attachment DROP CONSTRAINT IF EXISTS llm_message_attachment_conversation_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_memory_embedding DROP CONSTRAINT IF EXISTS llm_memory_embedding_memory_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_agent_version DROP CONSTRAINT IF EXISTS llm_agent_version_prompt_version_id_fkey;
ALTER TABLE IF EXISTS ONLY public.llm_agent_version DROP CONSTRAINT IF EXISTS llm_agent_version_agent_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_space DROP CONSTRAINT IF EXISTS kb_space_owner_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_space_grant DROP CONSTRAINT IF EXISTS kb_space_grant_space_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_space_grant DROP CONSTRAINT IF EXISTS kb_space_grant_role_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_space DROP CONSTRAINT IF EXISTS kb_space_dept_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_query_log DROP CONSTRAINT IF EXISTS kb_query_log_user_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_ingest_job DROP CONSTRAINT IF EXISTS kb_ingest_job_folder_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_ingest_job DROP CONSTRAINT IF EXISTS kb_ingest_job_doc_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_folder DROP CONSTRAINT IF EXISTS kb_folder_space_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_folder DROP CONSTRAINT IF EXISTS kb_folder_parent_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_document DROP CONSTRAINT IF EXISTS kb_document_space_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_document DROP CONSTRAINT IF EXISTS kb_document_folder_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_document DROP CONSTRAINT IF EXISTS kb_document_file_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_chunk DROP CONSTRAINT IF EXISTS kb_chunk_space_id_fkey;
ALTER TABLE IF EXISTS ONLY public.kb_chunk DROP CONSTRAINT IF EXISTS kb_chunk_doc_id_fkey;
ALTER TABLE IF EXISTS ONLY public.fin_voucher DROP CONSTRAINT IF EXISTS fin_voucher_dept_id_fkey;
ALTER TABLE IF EXISTS ONLY public.fin_voucher DROP CONSTRAINT IF EXISTS fin_voucher_account_id_fkey;
ALTER TABLE IF EXISTS ONLY public.fin_budget DROP CONSTRAINT IF EXISTS fin_budget_dept_id_fkey;
DROP INDEX IF EXISTS public.ux_storage_default;
DROP INDEX IF EXISTS public.ux_llm_memory_source_message;
DROP INDEX IF EXISTS public.ux_file_uploader_hash;
DROP INDEX IF EXISTS public.uq_sys_prompt_post;
DROP INDEX IF EXISTS public.uq_sys_prompt_default;
DROP INDEX IF EXISTS public.uq_sys_menu_tool_id;
DROP INDEX IF EXISTS public.uq_llm_memory_active_dedupe;
DROP INDEX IF EXISTS public.uq_kb_space_name;
DROP INDEX IF EXISTS public.uq_kb_ingest_job_active_folder;
DROP INDEX IF EXISTS public.uq_kb_ingest_job_active_doc;
DROP INDEX IF EXISTS public.uq_kb_folder_name;
DROP INDEX IF EXISTS public.uq_kb_document_hash;
DROP INDEX IF EXISTS public.uq_fin_budget_dept_period_category;
DROP INDEX IF EXISTS public.idx_user_role_user;
DROP INDEX IF EXISTS public.idx_user_post;
DROP INDEX IF EXISTS public.idx_user_dept;
DROP INDEX IF EXISTS public.idx_user_deleted;
DROP INDEX IF EXISTS public.idx_user_create_by;
DROP INDEX IF EXISTS public.idx_role_tool_role;
DROP INDEX IF EXISTS public.idx_role_menu_role;
DROP INDEX IF EXISTS public.idx_prompt_history_prompt_version;
DROP INDEX IF EXISTS public.idx_prompt_eval_prompt_version;
DROP INDEX IF EXISTS public.idx_prompt_eval_created;
DROP INDEX IF EXISTS public.idx_oper_log_time;
DROP INDEX IF EXISTS public.idx_oper_log_dept;
DROP INDEX IF EXISTS public.idx_menu_tool;
DROP INDEX IF EXISTS public.idx_menu_pid;
DROP INDEX IF EXISTS public.idx_login_log_time;
DROP INDEX IF EXISTS public.idx_login_log_dept;
DROP INDEX IF EXISTS public.idx_llm_usage_daily_dept;
DROP INDEX IF EXISTS public.idx_llm_run_user;
DROP INDEX IF EXISTS public.idx_llm_run_trace;
DROP INDEX IF EXISTS public.idx_llm_run_step_kind_created;
DROP INDEX IF EXISTS public.idx_llm_run_claim;
DROP INDEX IF EXISTS public.idx_llm_message_conversation;
DROP INDEX IF EXISTS public.idx_llm_memory_scope;
DROP INDEX IF EXISTS public.idx_llm_memory_source_ids;
DROP INDEX IF EXISTS public.idx_llm_memory_expiry;
DROP INDEX IF EXISTS public.idx_llm_memory_embedding_hnsw;
DROP INDEX IF EXISTS public.idx_llm_conversation_user;
DROP INDEX IF EXISTS public.idx_llm_attachment_message;
DROP INDEX IF EXISTS public.idx_llm_attachment_file;
DROP INDEX IF EXISTS public.idx_llm_agent_version_agent;
DROP INDEX IF EXISTS public.idx_kb_space_owner;
DROP INDEX IF EXISTS public.idx_kb_space_grant_role;
DROP INDEX IF EXISTS public.idx_kb_space_dept;
DROP INDEX IF EXISTS public.idx_kb_query_log_user_time;
DROP INDEX IF EXISTS public.idx_kb_query_log_spaces;
DROP INDEX IF EXISTS public.idx_kb_ingest_job_folder;
DROP INDEX IF EXISTS public.idx_kb_ingest_job_doc;
DROP INDEX IF EXISTS public.idx_kb_ingest_job_claim;
DROP INDEX IF EXISTS public.idx_kb_folder_space_parent;
DROP INDEX IF EXISTS public.idx_kb_document_status;
DROP INDEX IF EXISTS public.idx_kb_document_space_folder;
DROP INDEX IF EXISTS public.idx_kb_chunk_space;
DROP INDEX IF EXISTS public.idx_kb_chunk_embedding_hnsw;
DROP INDEX IF EXISTS public.idx_kb_chunk_doc;
DROP INDEX IF EXISTS public.idx_fin_voucher_period_dept;
DROP INDEX IF EXISTS public.idx_fin_voucher_created_by;
DROP INDEX IF EXISTS public.idx_file_storage_hash;
DROP INDEX IF EXISTS public.idx_file_dept;
DROP INDEX IF EXISTS public.idx_file_create_by;
DROP INDEX IF EXISTS public.idx_dict_item_type;
DROP INDEX IF EXISTS public.idx_config_status;
ALTER TABLE IF EXISTS ONLY public.sys_prompt_history DROP CONSTRAINT IF EXISTS uq_prompt_history_version;
ALTER TABLE IF EXISTS ONLY public.llm_agent_version DROP CONSTRAINT IF EXISTS uq_llm_agent_version_no;
ALTER TABLE IF EXISTS ONLY public.llm_agent DROP CONSTRAINT IF EXISTS uq_llm_agent_code;
ALTER TABLE IF EXISTS ONLY public.kb_space_grant DROP CONSTRAINT IF EXISTS uq_kb_space_grant_space_role;
ALTER TABLE IF EXISTS ONLY public.kb_chunk DROP CONSTRAINT IF EXISTS uq_kb_chunk_doc_seq;
ALTER TABLE IF EXISTS ONLY public.sys_user DROP CONSTRAINT IF EXISTS sys_user_user_name_key;
ALTER TABLE IF EXISTS ONLY public.sys_user_role DROP CONSTRAINT IF EXISTS sys_user_role_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_user DROP CONSTRAINT IF EXISTS sys_user_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_tool DROP CONSTRAINT IF EXISTS sys_tool_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_tool DROP CONSTRAINT IF EXISTS sys_tool_name_key;
ALTER TABLE IF EXISTS ONLY public.sys_storage_setting DROP CONSTRAINT IF EXISTS sys_storage_setting_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_storage DROP CONSTRAINT IF EXISTS sys_storage_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_storage DROP CONSTRAINT IF EXISTS sys_storage_name_key;
ALTER TABLE IF EXISTS ONLY public.sys_role_tool DROP CONSTRAINT IF EXISTS sys_role_tool_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_role DROP CONSTRAINT IF EXISTS sys_role_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_menu DROP CONSTRAINT IF EXISTS sys_role_menu_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_role_dept DROP CONSTRAINT IF EXISTS sys_role_dept_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_role DROP CONSTRAINT IF EXISTS sys_role_code_key;
ALTER TABLE IF EXISTS ONLY public.sys_prompt DROP CONSTRAINT IF EXISTS sys_prompt_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_prompt_history DROP CONSTRAINT IF EXISTS sys_prompt_history_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_prompt_eval DROP CONSTRAINT IF EXISTS sys_prompt_eval_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_prompt DROP CONSTRAINT IF EXISTS sys_prompt_code_key;
ALTER TABLE IF EXISTS ONLY public.sys_post DROP CONSTRAINT IF EXISTS sys_post_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_post DROP CONSTRAINT IF EXISTS sys_post_name_key;
ALTER TABLE IF EXISTS ONLY public.sys_oper_log DROP CONSTRAINT IF EXISTS sys_oper_log_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_menu DROP CONSTRAINT IF EXISTS sys_menu_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_login_log DROP CONSTRAINT IF EXISTS sys_login_log_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_file DROP CONSTRAINT IF EXISTS sys_file_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_dict_type DROP CONSTRAINT IF EXISTS sys_dict_type_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_dict_type DROP CONSTRAINT IF EXISTS sys_dict_type_code_key;
ALTER TABLE IF EXISTS ONLY public.sys_dict_item DROP CONSTRAINT IF EXISTS sys_dict_item_type_id_value_key;
ALTER TABLE IF EXISTS ONLY public.sys_dict_item DROP CONSTRAINT IF EXISTS sys_dict_item_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_dept DROP CONSTRAINT IF EXISTS sys_dept_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_config DROP CONSTRAINT IF EXISTS sys_config_pkey;
ALTER TABLE IF EXISTS ONLY public.sys_config DROP CONSTRAINT IF EXISTS sys_config_config_key_key;
ALTER TABLE IF EXISTS ONLY public.llm_agent_version DROP CONSTRAINT IF EXISTS pk_llm_agent_version;
ALTER TABLE IF EXISTS ONLY public.llm_agent DROP CONSTRAINT IF EXISTS pk_llm_agent;
ALTER TABLE IF EXISTS ONLY public.kb_space_grant DROP CONSTRAINT IF EXISTS pk_kb_space_grant;
ALTER TABLE IF EXISTS ONLY public.kb_space DROP CONSTRAINT IF EXISTS pk_kb_space;
ALTER TABLE IF EXISTS ONLY public.kb_query_log DROP CONSTRAINT IF EXISTS pk_kb_query_log;
ALTER TABLE IF EXISTS ONLY public.kb_ingest_job DROP CONSTRAINT IF EXISTS pk_kb_ingest_job;
ALTER TABLE IF EXISTS ONLY public.kb_folder DROP CONSTRAINT IF EXISTS pk_kb_folder;
ALTER TABLE IF EXISTS ONLY public.kb_document DROP CONSTRAINT IF EXISTS pk_kb_document;
ALTER TABLE IF EXISTS ONLY public.kb_chunk DROP CONSTRAINT IF EXISTS pk_kb_chunk;
ALTER TABLE IF EXISTS ONLY public.llm_usage_daily DROP CONSTRAINT IF EXISTS llm_usage_daily_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_run_step DROP CONSTRAINT IF EXISTS llm_run_step_run_id_seq_key;
ALTER TABLE IF EXISTS ONLY public.llm_run_step DROP CONSTRAINT IF EXISTS llm_run_step_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_run DROP CONSTRAINT IF EXISTS llm_run_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_message DROP CONSTRAINT IF EXISTS llm_message_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_message DROP CONSTRAINT IF EXISTS llm_message_conversation_id_seq_key;
ALTER TABLE IF EXISTS ONLY public.llm_message_attachment DROP CONSTRAINT IF EXISTS llm_message_attachment_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_message_attachment DROP CONSTRAINT IF EXISTS llm_message_attachment_message_id_file_id_key;
ALTER TABLE IF EXISTS ONLY public.llm_memory DROP CONSTRAINT IF EXISTS llm_memory_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_memory_embedding DROP CONSTRAINT IF EXISTS llm_memory_embedding_pkey;
ALTER TABLE IF EXISTS ONLY public.llm_conversation DROP CONSTRAINT IF EXISTS llm_conversation_pkey;
ALTER TABLE IF EXISTS ONLY public.fin_voucher DROP CONSTRAINT IF EXISTS fin_voucher_voucher_no_key;
ALTER TABLE IF EXISTS ONLY public.fin_voucher DROP CONSTRAINT IF EXISTS fin_voucher_pkey;
ALTER TABLE IF EXISTS ONLY public.fin_budget DROP CONSTRAINT IF EXISTS fin_budget_pkey;
ALTER TABLE IF EXISTS ONLY public.fin_account DROP CONSTRAINT IF EXISTS fin_account_pkey;
ALTER TABLE IF EXISTS ONLY public.fin_account DROP CONSTRAINT IF EXISTS fin_account_code_key;
ALTER TABLE IF EXISTS ONLY public._sqlx_migrations DROP CONSTRAINT IF EXISTS _sqlx_migrations_pkey;
DROP TABLE IF EXISTS public.sys_user_role;
DROP TABLE IF EXISTS public.sys_user;
DROP TABLE IF EXISTS public.sys_tool;
DROP TABLE IF EXISTS public.sys_storage_setting;
DROP TABLE IF EXISTS public.sys_storage;
DROP TABLE IF EXISTS public.sys_role_tool;
DROP TABLE IF EXISTS public.sys_role_menu;
DROP TABLE IF EXISTS public.sys_role_dept;
DROP TABLE IF EXISTS public.sys_role;
DROP TABLE IF EXISTS public.sys_prompt_history;
DROP TABLE IF EXISTS public.sys_prompt_eval;
DROP TABLE IF EXISTS public.sys_prompt;
DROP TABLE IF EXISTS public.sys_post;
DROP TABLE IF EXISTS public.sys_oper_log;
DROP TABLE IF EXISTS public.sys_menu;
DROP TABLE IF EXISTS public.sys_login_log;
DROP TABLE IF EXISTS public.sys_file;
DROP TABLE IF EXISTS public.sys_dict_type;
DROP TABLE IF EXISTS public.sys_dict_item;
DROP TABLE IF EXISTS public.sys_dept;
DROP TABLE IF EXISTS public.sys_config;
DROP TABLE IF EXISTS public.llm_usage_daily;
DROP TABLE IF EXISTS public.llm_run_step;
DROP TABLE IF EXISTS public.llm_run;
DROP TABLE IF EXISTS public.llm_message_attachment;
DROP TABLE IF EXISTS public.llm_message;
DROP TABLE IF EXISTS public.llm_memory_embedding;
DROP TABLE IF EXISTS public.llm_memory;
DROP TABLE IF EXISTS public.llm_conversation;
DROP TABLE IF EXISTS public.llm_agent_version;
DROP TABLE IF EXISTS public.llm_agent;
DROP TABLE IF EXISTS public.kb_space_grant;
DROP TABLE IF EXISTS public.kb_space;
DROP TABLE IF EXISTS public.kb_query_log;
DROP TABLE IF EXISTS public.kb_ingest_job;
DROP TABLE IF EXISTS public.kb_folder;
DROP TABLE IF EXISTS public.kb_document;
DROP TABLE IF EXISTS public.kb_chunk;
DROP TABLE IF EXISTS public.fin_voucher;
DROP TABLE IF EXISTS public.fin_budget;
DROP TABLE IF EXISTS public.fin_account;
DROP TABLE IF EXISTS public._sqlx_migrations;
DROP TABLE IF EXISTS public._bak_0025_llm_memory;
DROP EXTENSION IF EXISTS vector;
--
-- Name: vector; Type: EXTENSION; Schema: -; Owner: -
--

CREATE EXTENSION IF NOT EXISTS vector WITH SCHEMA public;


--
-- Name: EXTENSION vector; Type: COMMENT; Schema: -; Owner: -
--

COMMENT ON EXTENSION vector IS 'vector data type and ivfflat and hnsw access methods';


SET default_tablespace = '';

SET default_table_access_method = heap;

--
-- Name: _bak_0025_llm_memory; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public._bak_0025_llm_memory (
    id bigint,
    scope_kind character varying(16),
    scope_id bigint,
    kind character varying(16),
    content text,
    source_message_id bigint,
    importance smallint,
    status character varying(16),
    expires_at timestamp with time zone,
    created_at timestamp with time zone,
    updated_at timestamp with time zone
);


--
-- Name: _sqlx_migrations; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public._sqlx_migrations (
    version bigint NOT NULL,
    description text NOT NULL,
    installed_on timestamp with time zone DEFAULT now() NOT NULL,
    success boolean NOT NULL,
    checksum bytea NOT NULL,
    execution_time bigint NOT NULL
);


--
-- Name: fin_account; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.fin_account (
    id bigint NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    category text NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT fin_account_category_check CHECK ((category = ANY (ARRAY['revenue'::text, 'expense'::text])))
);


--
-- Name: TABLE fin_account; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.fin_account IS '财务科目：收入 / 费用两类，供凭证引用与报表汇总';


--
-- Name: COLUMN fin_account.category; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.fin_account.category IS '科目类别：revenue 收入 / expense 费用';


--
-- Name: fin_budget; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.fin_budget (
    id bigint NOT NULL,
    dept_id bigint NOT NULL,
    period text NOT NULL,
    category text NOT NULL,
    amount_cents bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT fin_budget_category_check CHECK ((category = ANY (ARRAY['revenue'::text, 'expense'::text])))
);


--
-- Name: TABLE fin_budget; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.fin_budget IS '部门预算：按部门 + 期间 + 收支类别唯一，用于预算执行分析';


--
-- Name: COLUMN fin_budget.amount_cents; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.fin_budget.amount_cents IS '预算金额，单位：分';


--
-- Name: fin_voucher; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.fin_voucher (
    id bigint NOT NULL,
    voucher_no text NOT NULL,
    dept_id bigint NOT NULL,
    period text NOT NULL,
    voucher_date date NOT NULL,
    account_id bigint NOT NULL,
    summary text NOT NULL,
    debit_cents bigint DEFAULT 0 NOT NULL,
    credit_cents bigint DEFAULT 0 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE fin_voucher; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.fin_voucher IS '财务凭证（单行分录）：按部门归属，受调用者数据范围约束';


--
-- Name: COLUMN fin_voucher.period; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.fin_voucher.period IS '会计期间：YYYY-MM';


--
-- Name: COLUMN fin_voucher.debit_cents; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.fin_voucher.debit_cents IS '借方金额，单位：分';


--
-- Name: COLUMN fin_voucher.credit_cents; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.fin_voucher.credit_cents IS '贷方金额，单位：分';


--
-- Name: kb_chunk; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_chunk (
    id bigint NOT NULL,
    space_id bigint NOT NULL,
    doc_id bigint NOT NULL,
    seq integer NOT NULL,
    content text NOT NULL,
    token_count integer DEFAULT 0 NOT NULL,
    modality character varying(16) DEFAULT 'text'::character varying NOT NULL,
    asset_id bigint,
    page_no integer,
    bbox jsonb,
    ocr_confidence real,
    meta jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    embedding public.vector(1024),
    embedding_model character varying(128),
    embedding_dimension integer,
    embedded_at timestamp with time zone
);


--
-- Name: TABLE kb_chunk; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_chunk IS '知识库切片：检索单位；L6 起按同一模型写入向量，关键词检索保持可用';


--
-- Name: COLUMN kb_chunk.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.id IS '切片主键（雪花 id）';


--
-- Name: COLUMN kb_chunk.space_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.space_id IS '所属空间 id，冗余用于权限过滤';


--
-- Name: COLUMN kb_chunk.doc_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.doc_id IS '所属文档 id';


--
-- Name: COLUMN kb_chunk.seq; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.seq IS '文档内切片序号';


--
-- Name: COLUMN kb_chunk.content; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.content IS '切片正文';


--
-- Name: COLUMN kb_chunk.token_count; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.token_count IS '估算 token 数';


--
-- Name: COLUMN kb_chunk.modality; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.modality IS '模态：text/ocr/caption/image，默认 text';


--
-- Name: COLUMN kb_chunk.asset_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.asset_id IS '视觉资产 id，预留字段';


--
-- Name: COLUMN kb_chunk.page_no; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.page_no IS '页码，预留视觉/PDF 引用';


--
-- Name: COLUMN kb_chunk.bbox; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.bbox IS '区域坐标，预留视觉引用';


--
-- Name: COLUMN kb_chunk.ocr_confidence; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.ocr_confidence IS 'OCR 置信度，预留';


--
-- Name: COLUMN kb_chunk.meta; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.meta IS '切片扩展元数据';


--
-- Name: COLUMN kb_chunk.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.created_at IS '创建时间';


--
-- Name: COLUMN kb_chunk.embedding; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.embedding IS '文本嵌入，pgvector 余弦距离；未启用嵌入时为空';


--
-- Name: COLUMN kb_chunk.embedding_model; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.embedding_model IS '嵌入模型标识；不同模型不互相召回';


--
-- Name: COLUMN kb_chunk.embedding_dimension; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.embedding_dimension IS '向量维度，必须与列定义一致';


--
-- Name: COLUMN kb_chunk.embedded_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_chunk.embedded_at IS '最近一次写入向量的时间';


--
-- Name: kb_document; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_document (
    id bigint NOT NULL,
    space_id bigint NOT NULL,
    folder_id bigint NOT NULL,
    title character varying(256) NOT NULL,
    doc_type character varying(32) NOT NULL,
    file_id bigint,
    source_type character varying(32) DEFAULT 'upload'::character varying NOT NULL,
    external_id character varying(256),
    source_url text,
    sync_cursor text,
    source_meta jsonb,
    content_hash character varying(64),
    status smallint DEFAULT 0 NOT NULL,
    chunk_count integer DEFAULT 0 NOT NULL,
    error_msg text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT ck_kb_document_status CHECK ((status = ANY (ARRAY[0, 1, 2, 3, 4])))
);


--
-- Name: TABLE kb_document; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_document IS '知识库文档：引用 sys_file 或外部来源，不复制文件正文';


--
-- Name: COLUMN kb_document.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.id IS '文档主键（雪花 id）';


--
-- Name: COLUMN kb_document.space_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.space_id IS '所属空间 id';


--
-- Name: COLUMN kb_document.folder_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.folder_id IS '所属目录 id';


--
-- Name: COLUMN kb_document.title; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.title IS '文档标题';


--
-- Name: COLUMN kb_document.doc_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.doc_type IS '文档类型：markdown/text/pdf/docx/xlsx/html/image 等';


--
-- Name: COLUMN kb_document.file_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.file_id IS 'sys_file id；外部来源可为空';


--
-- Name: COLUMN kb_document.source_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.source_type IS '来源类型：upload/connector/url 等';


--
-- Name: COLUMN kb_document.external_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.external_id IS '外部来源唯一 id，做增量同步幂等';


--
-- Name: COLUMN kb_document.source_url; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.source_url IS '外部来源地址';


--
-- Name: COLUMN kb_document.sync_cursor; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.sync_cursor IS '连接器同步游标';


--
-- Name: COLUMN kb_document.source_meta; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.source_meta IS '来源扩展元数据';


--
-- Name: COLUMN kb_document.content_hash; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.content_hash IS '内容哈希，用于同空间去重';


--
-- Name: COLUMN kb_document.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.status IS '状态：0=草稿，1=解析中，2=已索引，3=失败，4=归档';


--
-- Name: COLUMN kb_document.chunk_count; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.chunk_count IS '切片数缓存';


--
-- Name: COLUMN kb_document.error_msg; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.error_msg IS '最近一次失败原因';


--
-- Name: COLUMN kb_document.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.created_by IS '创建人';


--
-- Name: COLUMN kb_document.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.created_at IS '创建时间';


--
-- Name: COLUMN kb_document.updated_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.updated_by IS '更新人';


--
-- Name: COLUMN kb_document.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.updated_at IS '更新时间';


--
-- Name: COLUMN kb_document.deleted_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_document.deleted_at IS '软删时间；空表示未删除';


--
-- Name: kb_folder; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_folder (
    id bigint NOT NULL,
    space_id bigint NOT NULL,
    parent_id bigint,
    name character varying(128) NOT NULL,
    ancestors text DEFAULT ''::text NOT NULL,
    summary text,
    summary_status smallint DEFAULT 0 NOT NULL,
    summary_version integer DEFAULT 0 NOT NULL,
    doc_count integer DEFAULT 0 NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    summary_source smallint DEFAULT 0 NOT NULL,
    summary_prompt_version character varying(64),
    summary_compiled_at timestamp with time zone,
    CONSTRAINT ck_kb_folder_summary_source CHECK ((summary_source = ANY (ARRAY[0, 1, 2]))),
    CONSTRAINT ck_kb_folder_summary_status CHECK ((summary_status = ANY (ARRAY[0, 1, 2, 3])))
);


--
-- Name: TABLE kb_folder; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_folder IS '知识库目录：空间内树形组织，承载 llm_wiki 概要';


--
-- Name: COLUMN kb_folder.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.id IS '目录主键（雪花 id）';


--
-- Name: COLUMN kb_folder.space_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.space_id IS '所属空间 id';


--
-- Name: COLUMN kb_folder.parent_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.parent_id IS '父目录 id；根目录为空';


--
-- Name: COLUMN kb_folder.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.name IS '目录名称';


--
-- Name: COLUMN kb_folder.ancestors; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.ancestors IS '祖先路径，形如 /1/2/';


--
-- Name: COLUMN kb_folder.summary; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary IS '目录概要正文';


--
-- Name: COLUMN kb_folder.summary_status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary_status IS '概要状态：0=无，1=编译中，2=已编译，3=失败';


--
-- Name: COLUMN kb_folder.summary_version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary_version IS '概要版本号，编译成功后递增';


--
-- Name: COLUMN kb_folder.doc_count; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.doc_count IS '目录内文档数缓存';


--
-- Name: COLUMN kb_folder.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.sort IS '同级排序值';


--
-- Name: COLUMN kb_folder.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.created_by IS '创建人';


--
-- Name: COLUMN kb_folder.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.created_at IS '创建时间';


--
-- Name: COLUMN kb_folder.updated_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.updated_by IS '更新人';


--
-- Name: COLUMN kb_folder.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.updated_at IS '更新时间';


--
-- Name: COLUMN kb_folder.deleted_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.deleted_at IS '软删时间；空表示未删除';


--
-- Name: COLUMN kb_folder.summary_source; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary_source IS '概要来源：0=无，1=AI 编译，2=人工编辑';


--
-- Name: COLUMN kb_folder.summary_prompt_version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary_prompt_version IS '编译所用提示词版本；人工编辑为空';


--
-- Name: COLUMN kb_folder.summary_compiled_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_folder.summary_compiled_at IS '最近一次编译 / 人工编辑时间';


--
-- Name: kb_ingest_job; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_ingest_job (
    id bigint NOT NULL,
    doc_id bigint,
    job_type character varying(16) DEFAULT 'ingest'::character varying NOT NULL,
    stage character varying(32),
    status smallint DEFAULT 0 NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 3 NOT NULL,
    next_run_at timestamp with time zone DEFAULT now() NOT NULL,
    lease_until timestamp with time zone,
    last_error text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    folder_id bigint,
    CONSTRAINT ck_kb_ingest_job_status CHECK ((status = ANY (ARRAY[0, 1, 2, 3, 4])))
);


--
-- Name: TABLE kb_ingest_job; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_ingest_job IS '知识库异步任务：摄取 / 编译 / 重建，支持租约与重试';


--
-- Name: COLUMN kb_ingest_job.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.id IS '任务主键（雪花 id）';


--
-- Name: COLUMN kb_ingest_job.doc_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.doc_id IS '关联文档 id；编译任务为空';


--
-- Name: COLUMN kb_ingest_job.job_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.job_type IS '任务类型：ingest/compile/reindex';


--
-- Name: COLUMN kb_ingest_job.stage; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.stage IS '当前阶段：queued/parse/chunk/index/compile 等';


--
-- Name: COLUMN kb_ingest_job.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.status IS '状态：0=排队，1=运行，2=成功，3=失败，4=死信';


--
-- Name: COLUMN kb_ingest_job.attempt; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.attempt IS '已尝试次数';


--
-- Name: COLUMN kb_ingest_job.max_attempts; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.max_attempts IS '最大尝试次数';


--
-- Name: COLUMN kb_ingest_job.next_run_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.next_run_at IS '下次可执行时间';


--
-- Name: COLUMN kb_ingest_job.lease_until; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.lease_until IS '租约到期时间，防并发领取';


--
-- Name: COLUMN kb_ingest_job.last_error; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.last_error IS '最近一次错误';


--
-- Name: COLUMN kb_ingest_job.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.created_at IS '创建时间';


--
-- Name: COLUMN kb_ingest_job.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.updated_at IS '更新时间';


--
-- Name: COLUMN kb_ingest_job.folder_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_ingest_job.folder_id IS '关联目录 id；编译任务使用';


--
-- Name: kb_query_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_query_log (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    space_ids bigint[] DEFAULT '{}'::bigint[] NOT NULL,
    query text NOT NULL,
    hits integer DEFAULT 0 NOT NULL,
    latency_ms integer DEFAULT 0 NOT NULL,
    run_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE kb_query_log; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_query_log IS '知识库检索日志：用于审计、调优与评测';


--
-- Name: COLUMN kb_query_log.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.id IS '日志主键（雪花 id）';


--
-- Name: COLUMN kb_query_log.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.user_id IS '检索用户 id';


--
-- Name: COLUMN kb_query_log.space_ids; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.space_ids IS '本次检索覆盖的空间 id 集合';


--
-- Name: COLUMN kb_query_log.query; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.query IS '查询文本';


--
-- Name: COLUMN kb_query_log.hits; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.hits IS '命中数';


--
-- Name: COLUMN kb_query_log.latency_ms; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.latency_ms IS '耗时毫秒';


--
-- Name: COLUMN kb_query_log.run_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.run_id IS '关联 LLM run id，可为空';


--
-- Name: COLUMN kb_query_log.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_query_log.created_at IS '创建时间';


--
-- Name: kb_space; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_space (
    id bigint NOT NULL,
    name character varying(128) NOT NULL,
    description text,
    space_type smallint NOT NULL,
    owner_id bigint NOT NULL,
    dept_id bigint,
    status smallint DEFAULT 1 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT ck_kb_space_status CHECK ((status = ANY (ARRAY[1, 2]))),
    CONSTRAINT ck_kb_space_type CHECK ((space_type = ANY (ARRAY[1, 2, 3])))
);


--
-- Name: TABLE kb_space; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_space IS '知识库空间：个人 / 部门 / 公司三级资源容器';


--
-- Name: COLUMN kb_space.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.id IS '空间主键（雪花 id）';


--
-- Name: COLUMN kb_space.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.name IS '空间名称';


--
-- Name: COLUMN kb_space.description; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.description IS '空间描述';


--
-- Name: COLUMN kb_space.space_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.space_type IS '空间类型：1=个人，2=部门，3=公司';


--
-- Name: COLUMN kb_space.owner_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.owner_id IS '空间 owner，拥有全部等级';


--
-- Name: COLUMN kb_space.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.dept_id IS '部门空间归属部门；个人/公司为空';


--
-- Name: COLUMN kb_space.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.status IS '状态：1=启用，2=归档';


--
-- Name: COLUMN kb_space.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.created_by IS '创建人';


--
-- Name: COLUMN kb_space.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.created_at IS '创建时间';


--
-- Name: COLUMN kb_space.updated_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.updated_by IS '更新人';


--
-- Name: COLUMN kb_space.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.updated_at IS '更新时间';


--
-- Name: COLUMN kb_space.deleted_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space.deleted_at IS '软删时间；空表示未删除';


--
-- Name: kb_space_grant; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.kb_space_grant (
    id bigint NOT NULL,
    space_id bigint NOT NULL,
    role_id bigint NOT NULL,
    grant_level smallint NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_kb_space_grant_level CHECK ((grant_level = ANY (ARRAY[1, 2, 3, 4])))
);


--
-- Name: TABLE kb_space_grant; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.kb_space_grant IS '空间额外授权：角色 × 空间 × 等级；基线可见性不落此表';


--
-- Name: COLUMN kb_space_grant.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.id IS '授权主键（雪花 id）';


--
-- Name: COLUMN kb_space_grant.space_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.space_id IS '知识库空间 id';


--
-- Name: COLUMN kb_space_grant.role_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.role_id IS '角色 id，授权以角色为唯一来源';


--
-- Name: COLUMN kb_space_grant.grant_level; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.grant_level IS '等级：1=读，2=问，3=写，4=管理';


--
-- Name: COLUMN kb_space_grant.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.created_by IS '创建人';


--
-- Name: COLUMN kb_space_grant.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.created_at IS '创建时间';


--
-- Name: COLUMN kb_space_grant.updated_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.updated_by IS '更新人';


--
-- Name: COLUMN kb_space_grant.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.kb_space_grant.updated_at IS '更新时间';


--
-- Name: llm_agent; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_agent (
    id bigint NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description character varying(512),
    status smallint DEFAULT 0 NOT NULL,
    current_version_id bigint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_llm_agent_status CHECK ((status = ANY (ARRAY[0, 1, 2])))
);


--
-- Name: TABLE llm_agent; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_agent IS 'LLM Agent：稳定身份与当前发布版本指针';


--
-- Name: COLUMN llm_agent.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.id IS 'Agent 主键（雪花 id）';


--
-- Name: COLUMN llm_agent.code; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.code IS '稳定编码，创建后不可修改';


--
-- Name: COLUMN llm_agent.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.name IS '展示名称';


--
-- Name: COLUMN llm_agent.description; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.description IS '描述';


--
-- Name: COLUMN llm_agent.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.status IS '状态：0=草稿，1=已发布，2=已停用';


--
-- Name: COLUMN llm_agent.current_version_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.current_version_id IS '当前发布版本 id；只指向已发布版本';


--
-- Name: COLUMN llm_agent.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.created_by IS '创建人';


--
-- Name: COLUMN llm_agent.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.created_at IS '创建时间';


--
-- Name: COLUMN llm_agent.updated_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.updated_by IS '更新人';


--
-- Name: COLUMN llm_agent.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent.updated_at IS '更新时间';


--
-- Name: llm_agent_version; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_agent_version (
    id bigint NOT NULL,
    agent_id bigint NOT NULL,
    version_no integer NOT NULL,
    prompt_version_id bigint NOT NULL,
    tool_whitelist jsonb,
    kb_space_ids bigint[],
    model_config jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 0 NOT NULL,
    published_by bigint,
    published_at timestamp with time zone,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_llm_agent_version_status CHECK ((status = ANY (ARRAY[0, 1, 2])))
);


--
-- Name: TABLE llm_agent_version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_agent_version IS 'Agent 版本：提示词引用、工具白名单、知识空间与模型参数';


--
-- Name: COLUMN llm_agent_version.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.id IS '版本主键（雪花 id）';


--
-- Name: COLUMN llm_agent_version.agent_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.agent_id IS '所属 Agent';


--
-- Name: COLUMN llm_agent_version.version_no; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.version_no IS 'Agent 内版本号，从 1 递增';


--
-- Name: COLUMN llm_agent_version.prompt_version_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.prompt_version_id IS 'sys_prompt_history.id；不复制提示词正文';


--
-- Name: COLUMN llm_agent_version.tool_whitelist; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.tool_whitelist IS '工具白名单：null=不限制，[]=无工具';


--
-- Name: COLUMN llm_agent_version.kb_space_ids; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.kb_space_ids IS '知识空间范围：null/空=不额外收窄';


--
-- Name: COLUMN llm_agent_version.model_config; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.model_config IS '模型参数：model/temperature/maxTokens';


--
-- Name: COLUMN llm_agent_version.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.status IS '状态：0=草稿，1=已发布，2=归档';


--
-- Name: COLUMN llm_agent_version.published_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.published_by IS '发布人';


--
-- Name: COLUMN llm_agent_version.published_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.published_at IS '发布时间';


--
-- Name: COLUMN llm_agent_version.created_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.created_by IS '创建人';


--
-- Name: COLUMN llm_agent_version.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_agent_version.created_at IS '创建时间';


--
-- Name: llm_conversation; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_conversation (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    title text DEFAULT '新对话'::text NOT NULL,
    next_seq bigint DEFAULT 0 NOT NULL,
    last_message_at timestamp with time zone DEFAULT now() NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    agent_id bigint
);


--
-- Name: TABLE llm_conversation; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_conversation IS '大模型会话：归属单个用户，读取与写入始终按会话归属校验';


--
-- Name: COLUMN llm_conversation.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.id IS '会话主键（雪花 id）';


--
-- Name: COLUMN llm_conversation.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.user_id IS '会话归属用户 id，越权校验的唯一依据';


--
-- Name: COLUMN llm_conversation.title; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.title IS '会话标题；初始为「新对话」，首轮回复后由模型总结覆盖';


--
-- Name: COLUMN llm_conversation.next_seq; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.next_seq IS '下一条消息序号；在会话行上原子自增，避免并发重号';


--
-- Name: COLUMN llm_conversation.last_message_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.last_message_at IS '最后消息时间，会话列表按其倒序';


--
-- Name: COLUMN llm_conversation.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.created_at IS '创建时间';


--
-- Name: COLUMN llm_conversation.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_conversation.updated_at IS '更新时间';


--
-- Name: llm_memory; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_memory (
    id bigint NOT NULL,
    scope_kind character varying(16) NOT NULL,
    scope_id bigint NOT NULL,
    kind character varying(16) DEFAULT 'fact'::character varying NOT NULL,
    content text NOT NULL,
    source_message_id bigint,
    importance smallint DEFAULT 3 NOT NULL,
    status character varying(16) DEFAULT 'active'::character varying NOT NULL,
    expires_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    source character varying(16) DEFAULT 'tool'::character varying NOT NULL,
    confidence real DEFAULT 1.0 NOT NULL,
    dedupe_key text,
    superseded_by bigint,
    source_ids bigint[] DEFAULT '{}'::bigint[] NOT NULL
);


--
-- Name: TABLE llm_memory; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_memory IS '长期记忆：按作用域检索并在上下文装配时注入';


--
-- Name: COLUMN llm_memory.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.id IS '记忆主键（雪花 id）';


--
-- Name: COLUMN llm_memory.scope_kind; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.scope_kind IS '作用域类别：user（跨会话）/ conversation（单会话）';


--
-- Name: COLUMN llm_memory.scope_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.scope_id IS '作用域 id：用户 id 或会话 id';


--
-- Name: COLUMN llm_memory.kind; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.kind IS '记忆类别：fact / preference / summary';


--
-- Name: COLUMN llm_memory.content; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.content IS '记忆正文；注入时折叠换行';


--
-- Name: COLUMN llm_memory.source_message_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.source_message_id IS '来源消息 id，注入时标注出处';


--
-- Name: COLUMN llm_memory.importance; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.importance IS '重要度 1-5，参与检索评分';


--
-- Name: COLUMN llm_memory.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.status IS '状态：active / expired / deleted；非 active 不再注入';


--
-- Name: COLUMN llm_memory.expires_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.expires_at IS '过期时间；为空表示不过期';


--
-- Name: COLUMN llm_memory.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.created_at IS '创建时间';


--
-- Name: COLUMN llm_memory.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.updated_at IS '更新时间，同时作为时间衰减基准';


--
-- Name: COLUMN llm_memory.source; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.source IS '记忆来源：explicit / tool / inferred，决定冲突覆盖优先级';


--
-- Name: COLUMN llm_memory.confidence; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.confidence IS '置信度 0-1；推断记忆低于显式 / 工具';


--
-- Name: COLUMN llm_memory.dedupe_key; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.dedupe_key IS '去重键：同作用域内合并同一条事实；摘要为空';


--
-- Name: COLUMN llm_memory.superseded_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.superseded_by IS '被哪条新记忆替代；删除原记忆时按血缘处理';


--
-- Name: COLUMN llm_memory.source_ids; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory.source_ids IS '派生记忆所依据的原记忆 id；删除原记忆时级联失效';


--
-- Name: llm_memory_embedding; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_memory_embedding (
    memory_id bigint NOT NULL,
    model character varying(128) NOT NULL,
    dimension integer NOT NULL,
    embedding public.vector(1024) NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE llm_memory_embedding; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_memory_embedding IS '长期记忆向量：按余弦距离召回，可选运维表';


--
-- Name: COLUMN llm_memory_embedding.memory_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory_embedding.memory_id IS '记忆 id，随 llm_memory 删除级联清理';


--
-- Name: COLUMN llm_memory_embedding.model; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory_embedding.model IS '嵌入模型标识；不同模型不互相召回';


--
-- Name: COLUMN llm_memory_embedding.dimension; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory_embedding.dimension IS '向量维度，必须与列定义一致';


--
-- Name: COLUMN llm_memory_embedding.embedding; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory_embedding.embedding IS '嵌入向量，查询使用 <=> 余弦距离';


--
-- Name: COLUMN llm_memory_embedding.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_memory_embedding.updated_at IS '最近一次写入时间';


--
-- Name: llm_message; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_message (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    seq bigint NOT NULL,
    role character varying(16) NOT NULL,
    content text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE llm_message; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_message IS '大模型会话消息：按 (conversation_id, seq) 唯一递增';


--
-- Name: COLUMN llm_message.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.id IS '消息主键（雪花 id）';


--
-- Name: COLUMN llm_message.conversation_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.conversation_id IS '所属会话 id';


--
-- Name: COLUMN llm_message.seq; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.seq IS '会话内递增序号，与 conversation_id 组合唯一';


--
-- Name: COLUMN llm_message.role; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.role IS '角色：system / user / assistant / tool';


--
-- Name: COLUMN llm_message.content; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.content IS '消息正文，纯文本；附件另行记录';


--
-- Name: COLUMN llm_message.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message.created_at IS '创建时间';


--
-- Name: llm_message_attachment; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_message_attachment (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    message_id bigint NOT NULL,
    file_id bigint NOT NULL,
    name text NOT NULL,
    mime text,
    size bigint NOT NULL,
    path text,
    sort integer DEFAULT 0 NOT NULL,
    batch_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE llm_message_attachment; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_message_attachment IS '大模型消息附件：只记文件 id 与展示快照，字节保存在对象存储';


--
-- Name: COLUMN llm_message_attachment.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.id IS '附件主键（雪花 id）';


--
-- Name: COLUMN llm_message_attachment.conversation_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.conversation_id IS '所属会话 id，便于按会话校验归属';


--
-- Name: COLUMN llm_message_attachment.message_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.message_id IS '所属消息 id';


--
-- Name: COLUMN llm_message_attachment.file_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.file_id IS '引用 sys_file.id，唯一权威引用';


--
-- Name: COLUMN llm_message_attachment.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.name IS '展示用文件名快照，文件改名不影响历史展示';


--
-- Name: COLUMN llm_message_attachment.mime; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.mime IS '展示用 MIME 类型快照';


--
-- Name: COLUMN llm_message_attachment.size; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.size IS '展示用文件大小快照，单位字节';


--
-- Name: COLUMN llm_message_attachment.path; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.path IS '文件夹内相对路径，仅用于展示，不参与任何路径语义';


--
-- Name: COLUMN llm_message_attachment.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.sort IS '客户端上传顺序';


--
-- Name: COLUMN llm_message_attachment.batch_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.batch_id IS '同一次批量或文件夹上传的分组标识';


--
-- Name: COLUMN llm_message_attachment.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_message_attachment.created_at IS '创建时间';


--
-- Name: llm_run; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_run (
    id bigint NOT NULL,
    conversation_id bigint NOT NULL,
    user_id bigint NOT NULL,
    status character varying(24) DEFAULT 'queued'::character varying NOT NULL,
    stop_reason character varying(32),
    step_count integer DEFAULT 0 NOT NULL,
    tool_call_count integer DEFAULT 0 NOT NULL,
    input_tokens bigint DEFAULT 0 NOT NULL,
    output_tokens bigint DEFAULT 0 NOT NULL,
    max_steps integer DEFAULT 0 NOT NULL,
    max_tool_calls integer DEFAULT 0 NOT NULL,
    deadline_at timestamp with time zone,
    cancel_requested boolean DEFAULT false NOT NULL,
    lease_owner text,
    lease_until timestamp with time zone,
    attempt integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 3 NOT NULL,
    run_after timestamp with time zone DEFAULT now() NOT NULL,
    last_error text,
    version bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    dept_id bigint,
    cost_micros bigint DEFAULT 0 NOT NULL,
    trace_id character varying(64),
    started_at timestamp with time zone,
    finished_at timestamp with time zone,
    prompt_version_id bigint,
    agent_id bigint,
    agent_version_id bigint,
    locale character varying(16)
);


--
-- Name: TABLE llm_run; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_run IS '大模型运行：run 表即队列，状态与计数由持久化事实驱动';


--
-- Name: COLUMN llm_run.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.id IS '运行主键（雪花 id）';


--
-- Name: COLUMN llm_run.conversation_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.conversation_id IS '所属会话 id；删除会话级联清理运行';


--
-- Name: COLUMN llm_run.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.user_id IS '发起用户 id，领取后用于恢复调用者上下文';


--
-- Name: COLUMN llm_run.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.status IS '状态：queued / running / waiting_approval / completed / failed / cancelled';


--
-- Name: COLUMN llm_run.stop_reason; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.stop_reason IS '终止原因：completed / cancelled / deadline / max_steps / max_tool_calls / token_budget / repeated_tool_call / empty_output / irrelevant_content';


--
-- Name: COLUMN llm_run.step_count; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.step_count IS '已完成 step 数，由 step 落库事务累加';


--
-- Name: COLUMN llm_run.tool_call_count; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.tool_call_count IS '已执行工具调用次数，由 step 落库事务累加';


--
-- Name: COLUMN llm_run.input_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.input_tokens IS '累计输入 token，按 step 累加';


--
-- Name: COLUMN llm_run.output_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.output_tokens IS '累计输出 token，按 step 累加';


--
-- Name: COLUMN llm_run.max_steps; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.max_steps IS '创建时的最大 step 数快照；0 表示不限';


--
-- Name: COLUMN llm_run.max_tool_calls; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.max_tool_calls IS '创建时的最大工具调用次数快照；0 表示不限';


--
-- Name: COLUMN llm_run.deadline_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.deadline_at IS '截止时间；为空表示不限';


--
-- Name: COLUMN llm_run.cancel_requested; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.cancel_requested IS '取消标记：持久事实，执行器每步检查';


--
-- Name: COLUMN llm_run.lease_owner; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.lease_owner IS '租约持有者标识，用于续租与回收判定';


--
-- Name: COLUMN llm_run.lease_until; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.lease_until IS '租约到期时间；过期后允许其他执行者接管';


--
-- Name: COLUMN llm_run.attempt; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.attempt IS '已领取次数；恢复扫描据此判定死信（L4 使用）';


--
-- Name: COLUMN llm_run.max_attempts; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.max_attempts IS '最大领取次数；超过后置 failed（L4 使用）';


--
-- Name: COLUMN llm_run.run_after; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.run_after IS '最早可执行时间，退避重试在此延后（L4 使用）';


--
-- Name: COLUMN llm_run.last_error; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.last_error IS '最近一次失败原因';


--
-- Name: COLUMN llm_run.version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.version IS '乐观锁版本号，每次状态或计数变更递增';


--
-- Name: COLUMN llm_run.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.created_at IS '创建时间';


--
-- Name: COLUMN llm_run.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.updated_at IS '更新时间';


--
-- Name: COLUMN llm_run.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.dept_id IS '发起用户所属部门 id；用量按部门聚合时使用';


--
-- Name: COLUMN llm_run.cost_micros; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.cost_micros IS '累计成本（微元），由 step 落库事务累加';


--
-- Name: COLUMN llm_run.trace_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.trace_id IS '追踪标识：串起 run、模型调用与工具执行';


--
-- Name: COLUMN llm_run.started_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.started_at IS '首次领取时间；领取延迟 = started_at - created_at';


--
-- Name: COLUMN llm_run.finished_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.finished_at IS '进入终态的时间';


--
-- Name: COLUMN llm_run.prompt_version_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run.prompt_version_id IS '本轮固定的提示词版本 id（sys_prompt_history.id）；为空表示使用 llm.system_prompt';

COMMENT ON COLUMN public.llm_run.locale IS '创建时的调用者界面语言（BCP 47，如 zh-CN / en-US）；重试与恢复 run 据此保持回答语言一致，为空表示不追加语言约束';


--
-- Name: llm_run_step; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_run_step (
    id bigint NOT NULL,
    run_id bigint NOT NULL,
    seq integer NOT NULL,
    kind character varying(16) NOT NULL,
    status character varying(16) DEFAULT 'succeeded'::character varying NOT NULL,
    request jsonb,
    response jsonb,
    error text,
    model text,
    input_tokens bigint DEFAULT 0 NOT NULL,
    output_tokens bigint DEFAULT 0 NOT NULL,
    latency_ms integer,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    cost_micros bigint DEFAULT 0 NOT NULL,
    first_token_ms integer,
    context_meta jsonb
);


--
-- Name: TABLE llm_run_step; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_run_step IS '大模型运行步骤：一次模型调用或一次工具执行各一条，按 (run_id, seq) 幂等';


--
-- Name: COLUMN llm_run_step.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.id IS '步骤主键（雪花 id）';


--
-- Name: COLUMN llm_run_step.run_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.run_id IS '所属运行 id';


--
-- Name: COLUMN llm_run_step.seq; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.seq IS '运行内递增序号，与 run_id 组合唯一；续跑按此顺序还原';


--
-- Name: COLUMN llm_run_step.kind; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.kind IS '步骤类别：model_call 模型调用 / tool_execute 工具执行';


--
-- Name: COLUMN llm_run_step.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.status IS '步骤结果：succeeded 成功 / failed 失败';


--
-- Name: COLUMN llm_run_step.request; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.request IS '请求快照 JSON：工具调用参数等';


--
-- Name: COLUMN llm_run_step.response; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.response IS '响应快照 JSON：模型正文与工具调用，或工具输出';


--
-- Name: COLUMN llm_run_step.error; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.error IS '失败原因';


--
-- Name: COLUMN llm_run_step.model; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.model IS '本次调用使用的模型标识';


--
-- Name: COLUMN llm_run_step.input_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.input_tokens IS '本次调用输入 token';


--
-- Name: COLUMN llm_run_step.output_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.output_tokens IS '本次调用输出 token';


--
-- Name: COLUMN llm_run_step.latency_ms; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.latency_ms IS '本次调用耗时，单位毫秒';


--
-- Name: COLUMN llm_run_step.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.created_at IS '创建时间';


--
-- Name: COLUMN llm_run_step.cost_micros; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.cost_micros IS '本次调用成本（微元）';


--
-- Name: COLUMN llm_run_step.first_token_ms; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.first_token_ms IS '流式首包耗时（毫秒）；工具步骤为空';


--
-- Name: COLUMN llm_run_step.context_meta; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_run_step.context_meta IS '上下文装配元数据：段 token、记忆 / 摘要 / 工作记忆标记与估算偏差';


--
-- Name: llm_usage_daily; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.llm_usage_daily (
    user_id bigint NOT NULL,
    dept_id bigint DEFAULT 0 NOT NULL,
    day date NOT NULL,
    model text NOT NULL,
    calls bigint DEFAULT 0 NOT NULL,
    input_tokens bigint DEFAULT 0 NOT NULL,
    output_tokens bigint DEFAULT 0 NOT NULL,
    cost_micros bigint DEFAULT 0 NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE llm_usage_daily; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.llm_usage_daily IS '大模型用量按天聚合：用户 × 自然日 × 模型，由 step 落库事务原子累加';


--
-- Name: COLUMN llm_usage_daily.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.user_id IS '发起用户 id';


--
-- Name: COLUMN llm_usage_daily.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.dept_id IS '发起用户所属部门 id；无部门时为 0';


--
-- Name: COLUMN llm_usage_daily.day; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.day IS '自然日（Asia/Shanghai）';


--
-- Name: COLUMN llm_usage_daily.model; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.model IS '模型标识；未建 llm_model 表前使用模型名';


--
-- Name: COLUMN llm_usage_daily.calls; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.calls IS '成功模型调用次数';


--
-- Name: COLUMN llm_usage_daily.input_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.input_tokens IS '累计输入 token';


--
-- Name: COLUMN llm_usage_daily.output_tokens; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.output_tokens IS '累计输出 token';


--
-- Name: COLUMN llm_usage_daily.cost_micros; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.cost_micros IS '累计成本（微元）';


--
-- Name: COLUMN llm_usage_daily.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.llm_usage_daily.updated_at IS '最后更新时间';


--
-- Name: sys_config; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_config (
    id bigint NOT NULL,
    config_key text NOT NULL,
    config_name text NOT NULL,
    config_value text DEFAULT ''::text NOT NULL,
    remark text,
    status smallint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_config_status CHECK ((status = ANY (ARRAY[0, 1])))
);


--
-- Name: TABLE sys_config; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_config IS '配置参数：全局运行参数，不参与数据范围；读取按 key 走缓存，写入使缓存失效';


--
-- Name: COLUMN sys_config.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.id IS '参数主键（雪花 id）';


--
-- Name: COLUMN sys_config.config_key; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.config_key IS '参数键，代码读取的唯一标识，创建后不可修改';


--
-- Name: COLUMN sys_config.config_name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.config_name IS '参数名称';


--
-- Name: COLUMN sys_config.config_value; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.config_value IS '参数值，统一以字符串存储';


--
-- Name: COLUMN sys_config.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.remark IS '备注';


--
-- Name: COLUMN sys_config.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.status IS '状态：0 停用 / 1 启用';


--
-- Name: COLUMN sys_config.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.created_at IS '创建时间';


--
-- Name: COLUMN sys_config.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_config.updated_at IS '更新时间';


--
-- Name: sys_dept; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_dept (
    id bigint NOT NULL,
    pid bigint,
    name text NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    leader text,
    status smallint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    ancestors text DEFAULT ''::text NOT NULL,
    dept_type text DEFAULT 'department'::text NOT NULL,
    CONSTRAINT sys_dept_dept_type_check CHECK ((dept_type = ANY (ARRAY['group'::text, 'department'::text, 'project'::text, 'team'::text])))
);


--
-- Name: TABLE sys_dept; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_dept IS '部门树：组织归属与数据范围的部门维度来源';


--
-- Name: COLUMN sys_dept.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.id IS '部门主键（雪花 id）';


--
-- Name: COLUMN sys_dept.pid; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.pid IS '上级部门 id；为空表示根部门';


--
-- Name: COLUMN sys_dept.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.name IS '部门名称';


--
-- Name: COLUMN sys_dept.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.sort IS '同级排序值，越小越靠前';


--
-- Name: COLUMN sys_dept.leader; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.leader IS '部门负责人姓名';


--
-- Name: COLUMN sys_dept.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_dept.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.created_at IS '创建时间';


--
-- Name: COLUMN sys_dept.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.updated_at IS '更新时间';


--
-- Name: COLUMN sys_dept.ancestors; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.ancestors IS '祖先路径，形如 0,<父 id>,...；根部门为 0，用于按子树收窄范围';


--
-- Name: COLUMN sys_dept.dept_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dept.dept_type IS '部门类型：group 集团 / department 部门 / project 项目 / team 小组；仅分类展示，不约束父子组合';


--
-- Name: sys_dict_item; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_dict_item (
    id bigint NOT NULL,
    type_id bigint NOT NULL,
    label text NOT NULL,
    value text NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE sys_dict_item; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_dict_item IS '字典项：同一字典类型下 value 唯一';


--
-- Name: COLUMN sys_dict_item.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.id IS '字典项主键（雪花 id）';


--
-- Name: COLUMN sys_dict_item.type_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.type_id IS '所属字典类型 id';


--
-- Name: COLUMN sys_dict_item.label; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.label IS '展示文案';


--
-- Name: COLUMN sys_dict_item.value; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.value IS '存储值';


--
-- Name: COLUMN sys_dict_item.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.sort IS '排序值，越小越靠前';


--
-- Name: COLUMN sys_dict_item.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_dict_item.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.remark IS '备注';


--
-- Name: COLUMN sys_dict_item.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.created_at IS '创建时间';


--
-- Name: COLUMN sys_dict_item.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_item.updated_at IS '更新时间';


--
-- Name: sys_dict_type; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_dict_type (
    id bigint NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE sys_dict_type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_dict_type IS '字典类型：可配置枚举统一收敛到字典管理，前端按 code 拉取启用项渲染';


--
-- Name: COLUMN sys_dict_type.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.id IS '字典类型主键（雪花 id）';


--
-- Name: COLUMN sys_dict_type.code; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.code IS '字典类型编码，全局唯一';


--
-- Name: COLUMN sys_dict_type.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.name IS '字典类型名称';


--
-- Name: COLUMN sys_dict_type.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_dict_type.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.remark IS '备注';


--
-- Name: COLUMN sys_dict_type.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.created_at IS '创建时间';


--
-- Name: COLUMN sys_dict_type.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_dict_type.updated_at IS '更新时间';


--
-- Name: sys_file; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_file (
    id bigint NOT NULL,
    storage_id bigint NOT NULL,
    content_hash text NOT NULL,
    name text NOT NULL,
    ext text,
    mime text,
    size bigint NOT NULL,
    dept_id bigint NOT NULL,
    create_by bigint NOT NULL,
    create_time timestamp with time zone DEFAULT now() NOT NULL,
    update_by bigint,
    update_time timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE sys_file; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_file IS '文件元数据：受控资源，携带部门与上传人归属；只存内容哈希，不存桶名、路径或 URL';


--
-- Name: COLUMN sys_file.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.id IS '文件主键（雪花 id）';


--
-- Name: COLUMN sys_file.storage_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.storage_id IS '所属存储连接 id';


--
-- Name: COLUMN sys_file.content_hash; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.content_hash IS '内容哈希；对象 key 由哈希派生，不同存储后端共用同一布局';


--
-- Name: COLUMN sys_file.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.name IS '原始文件名';


--
-- Name: COLUMN sys_file.ext; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.ext IS '扩展名';


--
-- Name: COLUMN sys_file.mime; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.mime IS 'MIME 类型';


--
-- Name: COLUMN sys_file.size; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.size IS '文件大小，单位字节';


--
-- Name: COLUMN sys_file.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.dept_id IS '归属部门，数据范围判定依据';


--
-- Name: COLUMN sys_file.create_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.create_by IS '上传人用户 id';


--
-- Name: COLUMN sys_file.create_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.create_time IS '创建时间';


--
-- Name: COLUMN sys_file.update_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.update_by IS '最后修改人用户 id';


--
-- Name: COLUMN sys_file.update_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_file.update_time IS '更新时间';


--
-- Name: sys_login_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_login_log (
    id bigint NOT NULL,
    user_id bigint,
    user_name text NOT NULL,
    ip text,
    user_agent text,
    status smallint NOT NULL,
    message text,
    login_time timestamp with time zone DEFAULT now() NOT NULL,
    dept_id bigint,
    create_by bigint
);


--
-- Name: TABLE sys_login_log; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_login_log IS '登录日志：部门与操作人按写入时快照落库，不接受后续变更';


--
-- Name: COLUMN sys_login_log.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.id IS '日志主键（雪花 id）';


--
-- Name: COLUMN sys_login_log.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.user_id IS '登录用户 id；登录失败且未匹配用户时可为空';


--
-- Name: COLUMN sys_login_log.user_name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.user_name IS '登录名快照';


--
-- Name: COLUMN sys_login_log.ip; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.ip IS '客户端 IP';


--
-- Name: COLUMN sys_login_log.user_agent; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.user_agent IS '客户端 User-Agent';


--
-- Name: COLUMN sys_login_log.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.status IS '结果：success 成功 / fail 失败';


--
-- Name: COLUMN sys_login_log.message; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.message IS '结果说明或失败原因';


--
-- Name: COLUMN sys_login_log.login_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.login_time IS '登录时间';


--
-- Name: COLUMN sys_login_log.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.dept_id IS '登录时部门快照';


--
-- Name: COLUMN sys_login_log.create_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_login_log.create_by IS '操作人快照，与 user_id 一致';


--
-- Name: sys_menu; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_menu (
    id bigint NOT NULL,
    pid bigint,
    type text NOT NULL,
    name text NOT NULL,
    title text NOT NULL,
    path text,
    component_path text,
    icon text,
    sort integer DEFAULT 0 NOT NULL,
    tool_id bigint,
    meta jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT sys_menu_type_check CHECK ((type = ANY (ARRAY['dir'::text, 'menu'::text, 'button'::text])))
);


--
-- Name: TABLE sys_menu; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_menu IS '菜单树：目录 / 菜单 / 按钮；按钮通过 tool_id 绑定工具，是工具授权的投影';


--
-- Name: COLUMN sys_menu.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.id IS '菜单主键（雪花 id）';


--
-- Name: COLUMN sys_menu.pid; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.pid IS '上级菜单 id；为空表示根节点';


--
-- Name: COLUMN sys_menu.type; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.type IS '节点类型：dir 目录 / menu 菜单 / button 按钮';


--
-- Name: COLUMN sys_menu.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.name IS '菜单名，前端路由与权限标识';


--
-- Name: COLUMN sys_menu.title; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.title IS '显示标题';


--
-- Name: COLUMN sys_menu.path; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.path IS '路由路径；按钮节点为空';


--
-- Name: COLUMN sys_menu.component_path; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.component_path IS '前端组件相对路径；目录与按钮为空';


--
-- Name: COLUMN sys_menu.icon; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.icon IS '图标名';


--
-- Name: COLUMN sys_menu.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.sort IS '同级排序值，越小越靠前';


--
-- Name: COLUMN sys_menu.tool_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.tool_id IS '按钮绑定的工具 id；一个工具最多绑定一个菜单节点（排他）';


--
-- Name: COLUMN sys_menu.meta; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.meta IS '扩展元信息 JSON，如 roles、pinTab';


--
-- Name: COLUMN sys_menu.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_menu.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.created_at IS '创建时间';


--
-- Name: COLUMN sys_menu.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_menu.updated_at IS '更新时间';


--
-- Name: sys_oper_log; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_oper_log (
    id bigint NOT NULL,
    user_id bigint,
    module text NOT NULL,
    action text NOT NULL,
    method text,
    path text,
    params jsonb,
    result text,
    cost_ms bigint,
    oper_time timestamp with time zone DEFAULT now() NOT NULL,
    dept_id bigint,
    create_by bigint
);


--
-- Name: TABLE sys_oper_log; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_oper_log IS '操作日志：部门与操作人按写入时快照落库，不接受后续变更';


--
-- Name: COLUMN sys_oper_log.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.id IS '日志主键（雪花 id）';


--
-- Name: COLUMN sys_oper_log.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.user_id IS '调用者用户 id';


--
-- Name: COLUMN sys_oper_log.module; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.module IS '业务模块';


--
-- Name: COLUMN sys_oper_log.action; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.action IS '动作名';


--
-- Name: COLUMN sys_oper_log.method; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.method IS 'HTTP 方法';


--
-- Name: COLUMN sys_oper_log.path; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.path IS '请求路径';


--
-- Name: COLUMN sys_oper_log.params; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.params IS '请求参数 JSON';


--
-- Name: COLUMN sys_oper_log.result; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.result IS '结果摘要；失败时为错误信息';


--
-- Name: COLUMN sys_oper_log.cost_ms; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.cost_ms IS '耗时，单位毫秒';


--
-- Name: COLUMN sys_oper_log.oper_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.oper_time IS '操作时间';


--
-- Name: COLUMN sys_oper_log.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.dept_id IS '写入时部门快照';


--
-- Name: COLUMN sys_oper_log.create_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_oper_log.create_by IS '写入时操作人快照';


--
-- Name: sys_post; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_post (
    id bigint NOT NULL,
    name text NOT NULL,
    description text NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE sys_post; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_post IS '岗位：全局配置，不归属部门，不参与数据范围';


--
-- Name: COLUMN sys_post.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.id IS '岗位主键（雪花 id）';


--
-- Name: COLUMN sys_post.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.name IS '岗位名称，全局唯一';


--
-- Name: COLUMN sys_post.description; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.description IS '岗位说明，必填';


--
-- Name: COLUMN sys_post.sort; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.sort IS '排序值，越小越靠前';


--
-- Name: COLUMN sys_post.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_post.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.created_at IS '创建时间';


--
-- Name: COLUMN sys_post.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_post.updated_at IS '更新时间';


--
-- Name: sys_prompt; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_prompt (
    id bigint NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description text,
    system_content text DEFAULT ''::text NOT NULL,
    user_content text DEFAULT ''::text NOT NULL,
    custom_variables jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    is_default boolean DEFAULT false NOT NULL,
    version_no integer DEFAULT 1 NOT NULL,
    created_by bigint,
    updated_by bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    post_id bigint,
    tool_whitelist jsonb,
    output_schema jsonb,
    tool_mode character varying(16) DEFAULT 'auto'::character varying NOT NULL,
    release_version_no integer,
    release_baseline_version_no integer,
    release_percent smallint DEFAULT 0 NOT NULL
);


--
-- Name: TABLE sys_prompt; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_prompt IS '提示词主表：系统提示词、用户提示词与自定义静态变量';


--
-- Name: COLUMN sys_prompt.code; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.code IS '稳定标识，创建后不可修改';


--
-- Name: COLUMN sys_prompt.system_content; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.system_content IS '系统提示词正文，支持声明式变量';


--
-- Name: COLUMN sys_prompt.user_content; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.user_content IS '用户提示词正文，每轮前置拼接到最后一条用户消息';


--
-- Name: COLUMN sys_prompt.custom_variables; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.custom_variables IS '自定义静态变量键值对，引用语法 {{custom.key}}';


--
-- Name: COLUMN sys_prompt.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.status IS '1 启用 / 0 停用';


--
-- Name: COLUMN sys_prompt.is_default; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.is_default IS '同一条启用中的默认提示词；唯一部分索引兜底';


--
-- Name: COLUMN sys_prompt.version_no; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.version_no IS '当前版本号，与 sys_prompt_history.version_no 对齐';


--
-- Name: COLUMN sys_prompt.post_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.post_id IS '绑定岗位；为空表示全局提示词';


--
-- Name: COLUMN sys_prompt.tool_whitelist; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt.tool_whitelist IS '工具白名单数组；为空表示不限制，空数组表示无工具';

-- 存量库增量补齐：输出契约（可选 JSON Schema）与工具策略
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS output_schema jsonb;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS tool_mode character varying(16) DEFAULT 'auto'::character varying NOT NULL;
COMMENT ON COLUMN public.sys_prompt.output_schema IS '最终回复需满足的 JSON Schema；为空表示不校验';
COMMENT ON COLUMN public.sys_prompt.tool_mode IS '工具策略：auto=按授权暴露，none=不向模型暴露工具';

-- 存量库增量补齐：灰度发布（目标版本 / 对照版本 / 比例）
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_version_no integer;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_baseline_version_no integer;
ALTER TABLE public.sys_prompt ADD COLUMN IF NOT EXISTS release_percent smallint DEFAULT 0 NOT NULL;
COMMENT ON COLUMN public.sys_prompt.release_version_no IS '灰度目标版本号；为空表示没有进行中的灰度';
COMMENT ON COLUMN public.sys_prompt.release_baseline_version_no IS '灰度对照组版本号；与目标版本一起生效';
COMMENT ON COLUMN public.sys_prompt.release_percent IS '灰度比例（1–99，命中目标版本的百分比）';


--
-- Name: sys_prompt_eval; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_prompt_eval (
    id bigint NOT NULL,
    prompt_id bigint NOT NULL,
    prompt_version_id bigint NOT NULL,
    version_no integer NOT NULL,
    status character varying(16) NOT NULL,
    total integer DEFAULT 0 NOT NULL,
    passed integer DEFAULT 0 NOT NULL,
    pass_rate real DEFAULT 0 NOT NULL,
    baseline_pass_rate real,
    input_tokens bigint DEFAULT 0 NOT NULL,
    output_tokens bigint DEFAULT 0 NOT NULL,
    cost_micros bigint DEFAULT 0 NOT NULL,
    provider character varying(64),
    model character varying(128),
    report jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_by bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);


--
-- Name: TABLE sys_prompt_eval; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_prompt_eval IS '提示词评测报告：显式评测归档，切换默认时读取最新报告做门禁';


--
-- Name: COLUMN sys_prompt_eval.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_eval.status IS 'passed / failed / error';


--
-- Name: COLUMN sys_prompt_eval.pass_rate; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_eval.pass_rate IS '通过率 0-1';


--
-- Name: COLUMN sys_prompt_eval.baseline_pass_rate; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_eval.baseline_pass_rate IS '评测时对比的上一版通过率';


--
-- Name: COLUMN sys_prompt_eval.report; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_eval.report IS '逐任务明细与检查项';


--
-- Name: sys_prompt_history; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_prompt_history (
    id bigint NOT NULL,
    prompt_id bigint NOT NULL,
    version_no integer NOT NULL,
    action text NOT NULL,
    snapshot jsonb NOT NULL,
    operator_user_id bigint,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT sys_prompt_history_action_check CHECK ((action = ANY (ARRAY['create'::text, 'update'::text, 'rollback'::text, 'delete'::text])))
);


--
-- Name: TABLE sys_prompt_history; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_prompt_history IS '提示词版本历史：create / update / rollback / delete 全量快照';


--
-- Name: COLUMN sys_prompt_history.version_no; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_history.version_no IS '同一提示词内单调递增，首次 create 为 1';


--
-- Name: COLUMN sys_prompt_history.action; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_history.action IS 'create / update / rollback / delete';


--
-- Name: COLUMN sys_prompt_history.snapshot; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_history.snapshot IS '当时提示词完整字段快照（JSONB）';


--
-- Name: COLUMN sys_prompt_history.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_prompt_history.remark IS 'rollback 时记录回滚目标版本号';


--
-- Name: sys_role; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_role (
    id bigint NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    data_scope text DEFAULT 'self'::text NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT sys_role_data_scope_check CHECK ((data_scope = ANY (ARRAY['all'::text, 'dept'::text, 'dept_and_children'::text, 'self'::text, 'custom'::text])))
);


--
-- Name: TABLE sys_role; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_role IS '角色：授权来源；数据范围为该角色的行级边界';


--
-- Name: COLUMN sys_role.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.id IS '角色主键（雪花 id）';


--
-- Name: COLUMN sys_role.code; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.code IS '角色编码，全局唯一；super 为内置超级管理员';


--
-- Name: COLUMN sys_role.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.name IS '角色名称';


--
-- Name: COLUMN sys_role.data_scope; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.data_scope IS '数据范围：all 全部 / dept 本部门 / dept_and_children 本部门及以下 / self 本人 / custom 自定义部门';


--
-- Name: COLUMN sys_role.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_role.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.remark IS '备注';


--
-- Name: COLUMN sys_role.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.created_at IS '创建时间';


--
-- Name: COLUMN sys_role.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role.updated_at IS '更新时间';


--
-- Name: sys_role_dept; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_role_dept (
    role_id bigint NOT NULL,
    dept_id bigint NOT NULL
);


--
-- Name: TABLE sys_role_dept; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_role_dept IS '角色自定义数据范围包含的部门；仅 data_scope=custom 时生效';


--
-- Name: COLUMN sys_role_dept.role_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_dept.role_id IS '角色 id';


--
-- Name: COLUMN sys_role_dept.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_dept.dept_id IS '纳入自定义范围的部门 id';


--
-- Name: sys_role_menu; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_role_menu (
    role_id bigint NOT NULL,
    menu_id bigint NOT NULL
);


--
-- Name: TABLE sys_role_menu; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_role_menu IS '角色可见的菜单与按钮；按钮可见即代表对应工具已授权';


--
-- Name: COLUMN sys_role_menu.role_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_menu.role_id IS '角色 id';


--
-- Name: COLUMN sys_role_menu.menu_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_menu.menu_id IS '菜单或按钮 id';


--
-- Name: sys_role_tool; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_role_tool (
    role_id bigint NOT NULL,
    tool_id bigint NOT NULL
);


--
-- Name: TABLE sys_role_tool; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_role_tool IS '角色与工具的授权关系；不携带部门归属，部门范围只在工具执行时作用于数据访问';


--
-- Name: COLUMN sys_role_tool.role_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_tool.role_id IS '角色 id';


--
-- Name: COLUMN sys_role_tool.tool_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_role_tool.tool_id IS '被授权的工具 id';


--
-- Name: sys_storage; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_storage (
    id bigint NOT NULL,
    name text NOT NULL,
    driver text NOT NULL,
    root_path text,
    endpoint text,
    region text,
    bucket text,
    access_key text,
    secret_key text,
    is_default boolean DEFAULT false NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_storage_driver CHECK ((driver = ANY (ARRAY['local'::text, 's3'::text])))
);


--
-- Name: TABLE sys_storage; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_storage IS '存储连接：本地磁盘与 S3 兼容对象存储；全局配置，豁免数据范围';


--
-- Name: COLUMN sys_storage.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.id IS '存储连接主键（雪花 id）';


--
-- Name: COLUMN sys_storage.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.name IS '连接名称，全局唯一';


--
-- Name: COLUMN sys_storage.driver; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.driver IS '驱动：local 本地磁盘 / s3 对象存储';


--
-- Name: COLUMN sys_storage.root_path; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.root_path IS '本地驱动的根目录';


--
-- Name: COLUMN sys_storage.endpoint; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.endpoint IS 'S3 兼容服务地址';


--
-- Name: COLUMN sys_storage.region; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.region IS 'S3 区域';


--
-- Name: COLUMN sys_storage.bucket; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.bucket IS 'S3 桶名';


--
-- Name: COLUMN sys_storage.access_key; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.access_key IS '访问密钥 id';


--
-- Name: COLUMN sys_storage.secret_key; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.secret_key IS '访问密钥，接口返回时脱敏';


--
-- Name: COLUMN sys_storage.is_default; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.is_default IS '是否为默认连接；全局最多一个为真';


--
-- Name: COLUMN sys_storage.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_storage.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.remark IS '备注';


--
-- Name: COLUMN sys_storage.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.created_at IS '创建时间';


--
-- Name: COLUMN sys_storage.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage.updated_at IS '更新时间';


--
-- Name: sys_storage_setting; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_storage_setting (
    id smallint NOT NULL,
    max_upload_mb bigint NOT NULL,
    update_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ck_storage_setting_single CHECK ((id = 1)),
    CONSTRAINT ck_storage_setting_upload CHECK ((max_upload_mb > 0))
);


--
-- Name: TABLE sys_storage_setting; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_storage_setting IS '全局上传设置：单行表，id 固定为 1，对所有存储连接生效';


--
-- Name: COLUMN sys_storage_setting.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage_setting.id IS '单行主键，固定为 1';


--
-- Name: COLUMN sys_storage_setting.max_upload_mb; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage_setting.max_upload_mb IS '单文件上传上限，单位 MB，全部存储连接共用';


--
-- Name: COLUMN sys_storage_setting.update_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage_setting.update_by IS '最后修改人用户 id';


--
-- Name: COLUMN sys_storage_setting.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_storage_setting.updated_at IS '更新时间';


--
-- Name: sys_tool; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_tool (
    id bigint NOT NULL,
    name text NOT NULL,
    description text NOT NULL,
    input_schema jsonb DEFAULT '{}'::jsonb NOT NULL,
    output_schema jsonb,
    exposure text DEFAULT 'both'::text NOT NULL,
    route text,
    source text DEFAULT 'macro'::text NOT NULL,
    version text DEFAULT '0.1.0'::text NOT NULL,
    status text DEFAULT 'registered'::text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    super_only boolean DEFAULT false NOT NULL,
    CONSTRAINT sys_tool_exposure_check CHECK ((exposure = ANY (ARRAY['llm'::text, 'api'::text, 'both'::text]))),
    CONSTRAINT sys_tool_status_check CHECK ((status = ANY (ARRAY['registered'::text, 'disabled'::text])))
);


--
-- Name: TABLE sys_tool; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_tool IS '工具：公共能力单元，不归属部门；注册不产生授权，可用性只由角色授权决定';


--
-- Name: COLUMN sys_tool.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.id IS '工具主键（雪花 id）';


--
-- Name: COLUMN sys_tool.name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.name IS '工具名，代码注册表与授权的唯一标识';


--
-- Name: COLUMN sys_tool.description; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.description IS '工具描述，随启动对账按代码注册表刷新';


--
-- Name: COLUMN sys_tool.input_schema; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.input_schema IS '入参 JSON Schema';


--
-- Name: COLUMN sys_tool.output_schema; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.output_schema IS '出参 JSON Schema，可为空';


--
-- Name: COLUMN sys_tool.exposure; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.exposure IS '暴露面：llm 仅大模型 / api 仅接口 / both 两者';


--
-- Name: COLUMN sys_tool.route; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.route IS 'HTTP 路由；仅 api 暴露时有值';


--
-- Name: COLUMN sys_tool.source; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.source IS '来源：macro 代码宏注册 / manual 手工接入';


--
-- Name: COLUMN sys_tool.version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.version IS '工具版本号';


--
-- Name: COLUMN sys_tool.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.status IS '状态：registered 已注册 / disabled 已停用';


--
-- Name: COLUMN sys_tool.created_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.created_at IS '创建时间';


--
-- Name: COLUMN sys_tool.updated_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.updated_at IS '更新时间';


--
-- Name: COLUMN sys_tool.super_only; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_tool.super_only IS '仅超级管理员可用；为真时不进入角色授权池';


--
-- Name: sys_user; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_user (
    id bigint NOT NULL,
    dept_id bigint NOT NULL,
    user_name text NOT NULL,
    password_hash text NOT NULL,
    nickname text,
    avatar text,
    gender smallint,
    email text,
    tel text,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    create_time timestamp with time zone DEFAULT now() NOT NULL,
    update_time timestamp with time zone DEFAULT now() NOT NULL,
    create_by bigint,
    update_by bigint,
    deleted_at timestamp with time zone,
    post_id bigint,
    token_version bigint DEFAULT 1 NOT NULL
);


--
-- Name: TABLE sys_user; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_user IS '用户账号：受控资源，部门与创建人构成数据范围归属';


--
-- Name: COLUMN sys_user.id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.id IS '用户主键（雪花 id）';


--
-- Name: COLUMN sys_user.dept_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.dept_id IS '所属部门 id，数据范围判定的归属依据';


--
-- Name: COLUMN sys_user.user_name; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.user_name IS '登录名，全局唯一';


--
-- Name: COLUMN sys_user.password_hash; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.password_hash IS '登录密码哈希，不保存明文';


--
-- Name: COLUMN sys_user.nickname; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.nickname IS '昵称';


--
-- Name: COLUMN sys_user.avatar; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.avatar IS '头像地址';


--
-- Name: COLUMN sys_user.gender; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.gender IS '性别：1 男 / 0 女，取值见字典 gender';


--
-- Name: COLUMN sys_user.email; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.email IS '邮箱';


--
-- Name: COLUMN sys_user.tel; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.tel IS '手机号';


--
-- Name: COLUMN sys_user.status; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.status IS '状态：1 启用 / 0 禁用';


--
-- Name: COLUMN sys_user.remark; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.remark IS '备注';


--
-- Name: COLUMN sys_user.create_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.create_time IS '创建时间';


--
-- Name: COLUMN sys_user.update_time; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.update_time IS '更新时间';


--
-- Name: COLUMN sys_user.create_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.create_by IS '创建人用户 id';


--
-- Name: COLUMN sys_user.update_by; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.update_by IS '最后修改人用户 id';


--
-- Name: COLUMN sys_user.deleted_at; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.deleted_at IS '逻辑删除时间；非空表示已删除，账号不可登录且不出现在列表，审计与日志保留';


--
-- Name: COLUMN sys_user.post_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.post_id IS '所属岗位 id，关联 sys_post';


--
-- Name: COLUMN sys_user.token_version; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user.token_version IS '令牌版本；改密、启停、删除时递增，使该用户已签发的 access / refresh 令牌立即失效';


--
-- Name: sys_user_role; Type: TABLE; Schema: public; Owner: -
--

CREATE TABLE public.sys_user_role (
    user_id bigint NOT NULL,
    role_id bigint NOT NULL
);


--
-- Name: TABLE sys_user_role; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON TABLE public.sys_user_role IS '用户与角色的多对多授权关系';


--
-- Name: COLUMN sys_user_role.user_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user_role.user_id IS '用户 id';


--
-- Name: COLUMN sys_user_role.role_id; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON COLUMN public.sys_user_role.role_id IS '角色 id';


--
-- Data for Name: _bak_0025_llm_memory; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public._bak_0025_llm_memory (id, scope_kind, scope_id, kind, content, source_message_id, importance, status, expires_at, created_at, updated_at) FROM stdin;
\.


--
-- Data for Name: _sqlx_migrations; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public._sqlx_migrations (version, description, installed_on, success, checksum, execution_time) FROM stdin;
1	init	2026-11-23 04:23:04.283752+00	t	\\xb59ac38dc3539cc08878cb197e4d0729817d31d42542881c5525b87ef8fe81193605d4fe393c6f3e676ea4dcb5d741fb	10025300
2	seed	2026-11-23 04:23:04.295281+00	t	\\x3a1f415a3a7b1235ded53e015a7fc974db5b0d8d42cb103a6fb20be58f247e337b4611b8c90c8efa05d160091eb354eb	4144900
3	dict menu	2026-11-23 04:53:42.030453+00	t	\\xd890b6ec37c737c82ad857577cf35c3ad575eb2141e68d293b6ca930ab9d098669222bc0ca76ab5109b2aa994a647da6	26614500
4	dict enums	2026-11-23 05:00:52.841502+00	t	\\xb26aeed9288f33151c387954a8568dfd6c50e5657cac81bb0edaa6701121bd292c1fb09c86f8365d9f32dd2c6fd9cd90	8363000
5	data permission	2026-11-23 06:07:57.716442+00	t	\\x3f0dd91276be441e7d79c411981363a45cf4eab8cc097584007577b831b817c3c13585f092694481fcd828ff25fd27b3	48534800
6	snowflake ids	2026-11-23 06:13:32.027354+00	t	\\x9f1e2be44de86b4aae78d201a7a718bf67b844532f2b3debe70148fc5740930293b75f7c12831eaa3df8570889e88b87	48519000
7	user profile reset	2026-11-23 08:18:56.019283+00	t	\\x27bbbf4121e2321ac09424add3885a998976e42ef1841c941a31afdf75217b957d0e0ad5d4bba2e30ebb46709720219c	7873300
8	role dept user	2026-11-23 08:18:56.029546+00	t	\\xba51b02e91fdbca71b2011005df088cdda47c606961eef100920e074f3ff44c8360ed6fd2cc7e460776178c7797a21e2	25390100
9	tool menu	2026-11-23 12:34:31.056017+00	t	\\xda2c69eb3713fdce52e7ea0175266ca2a70f4b2b3a42f1598416887aabd56896a92e1cbd0fb54301bbc9e58973ee83fe	29034600
10	post	2026-11-23 13:00:53.393928+00	t	\\x91629536daa01a8740f2b14984e121203a7f2927c85bf2d215e4a9e75b67cc298f051cab8230d5d0b2e3cfe4e4b28aff	21278300
11	token version	2026-11-23 14:01:20.654497+00	t	\\x17c81a3e2e994056fd730c1f295ec421362ad13dd7a8165d10d6757ba719c0cb22220c7034abfcb7dbbc3beb40b3c95f	4218900
12	read tool grants	2026-11-23 14:01:20.660413+00	t	\\x41d10c8d15daefbaae4a78bd6c830425ecb60aa3895bdf1223a35b151faf3505bf297086545a98832a08bdf72a4e89c0	6474400
13	file storage	2026-11-23 14:59:24.39463+00	t	\\xe643f9d7a541a08b42608c4e1b0aff400542d482b79a0f19cb38144c89538eee78e0985978d57f26fba7def07203d8b0	37462400
14	file upload dedupe	2026-11-23 15:24:24.535491+00	t	\\x65b5dc87fa0be90e3e72f8fbe7b301ad56bfd913f546f62105f6330d73e185c567c5a77919194e3a41586f695e8b1b21	20614100
15	tool menu binding	2026-11-24 03:05:14.978247+00	t	\\x32007cb2e5352dd48561eda385845ec579b6d496f4afb7fbc0937640804c27a8c7f2a4b91f76286140647af43e4b7f00	5589600
16	config	2026-11-24 03:30:10.572048+00	t	\\xdee30d1d5e8a0f4932dd1a2bbc48d0ef1bf61d3e98e7767c115725c397eef183f003c7ad67b1b2aabd39a0b573a41294	28832000
17	message push	2026-11-24 10:42:51.17267+00	t	\\x07261409dc22a588da84629becac59a5981ca44ab2558e475c9ff5f4911a35abd7d236517541fd0dcc0950fa758daae0	13756200
18	llm conversation	2026-11-25 03:42:08.413374+00	t	\\x6f3e8eba7525f2a70f654a1beb853197ae5714485aba0625927d7651ae81b1aefafa7afe9ea41c9384b4c4e2e44b7e06	47556500
19	llm message attachment	2026-11-25 04:48:27.094684+00	t	\\x4def258b9baa0b8ae0967bd22977cd928f659b041a519be2b6408108304dbb0a7e6fe7f436503519d054f4506c70c0a9	15850400
20	table comments	2026-11-25 06:38:40.235608+00	t	\\xba7dac826a323e88340fd12c52be33d7ea75f12da0d95447b6ff626b043e59be05a65d8b24d89adb4c4883c5328351e4	11739400
27	user me menu	2026-11-26 03:56:03.027869+00	t	\\x2a1691b356078f2de0c68df292413dd0505d06b46a6d23baa0ad04897be5653e83cc9113b85e591c7d0f73525dea6cb0	8530300
21	llm run	2026-11-25 11:49:00.3934+00	t	\\x4761f9241acf3c9c92af2b911bf60ee1768357bcca712eb544245618778c392db46ed4187aebb9f33cae4194e49acf51	18346000
22	llm run step	2026-11-25 11:49:00.414195+00	t	\\xdec17e58e484b220cd014517c8f70626a5629694cb1dcf3c4da8243d811a7d4412ec82afe668cb91f9ca545a27f0ca5a	14798800
23	llm memory	2026-11-25 11:49:00.430753+00	t	\\xa4b3fe88ebe5065edc4f3d2615ffb4ecb045b3361b147bf81cdda3bfc222300f5738b29e75cc8d09b5ab3929ba16332b	14767700
24	llm observability	2026-11-25 11:49:00.447418+00	t	\\x503e98745e8067049c6b62d847bd761c1fcbb80646e484689ae4d91a14f1cc3888b4d116b14d672950a34dcc6bf5b88b	19479100
25	llm memory idempotency	2026-11-25 15:41:41.210569+00	t	\\x5a24b9339e65f88285577d49a6e7a28b9a58ffae8efe9a84d7c7db20d531879ebf5e5373257028f1f16be3534dd0102e	15505500
26	llm chat menu	2026-11-25 15:41:41.228526+00	t	\\xb2757c61921c8fe6e03416974c91005d610f43d42d45b7c0bc9015752b3b217dda23c4957913f8d9eb597c135c2330b1	8643600
\.


--
-- Data for Name: fin_account; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.fin_account (id, code, name, category, status, created_at) FROM stdin;
\.


--
-- Data for Name: fin_budget; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.fin_budget (id, dept_id, period, category, amount_cents, created_at) FROM stdin;
\.


--
-- Data for Name: fin_voucher; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.fin_voucher (id, voucher_no, dept_id, period, voucher_date, account_id, summary, debit_cents, credit_cents, created_by, created_at) FROM stdin;
\.


--
-- Data for Name: kb_chunk; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_chunk (id, space_id, doc_id, seq, content, token_count, modality, asset_id, page_no, bbox, ocr_confidence, meta, created_at, embedding, embedding_model, embedding_dimension, embedded_at) FROM stdin;
\.


--
-- Data for Name: kb_document; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_document (id, space_id, folder_id, title, doc_type, file_id, source_type, external_id, source_url, sync_cursor, source_meta, content_hash, status, chunk_count, error_msg, created_by, created_at, updated_by, updated_at, deleted_at) FROM stdin;
\.


--
-- Data for Name: kb_folder; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_folder (id, space_id, parent_id, name, ancestors, summary, summary_status, summary_version, doc_count, sort, created_by, created_at, updated_by, updated_at, deleted_at, summary_source, summary_prompt_version, summary_compiled_at) FROM stdin;
\.


--
-- Data for Name: kb_ingest_job; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_ingest_job (id, doc_id, job_type, stage, status, attempt, max_attempts, next_run_at, lease_until, last_error, created_at, updated_at, folder_id) FROM stdin;
\.


--
-- Data for Name: kb_query_log; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_query_log (id, user_id, space_ids, query, hits, latency_ms, run_id, created_at) FROM stdin;
\.


--
-- Data for Name: kb_space; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_space (id, name, description, space_type, owner_id, dept_id, status, created_by, created_at, updated_by, updated_at, deleted_at) FROM stdin;
\.


--
-- Data for Name: kb_space_grant; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.kb_space_grant (id, space_id, role_id, grant_level, created_by, created_at, updated_by, updated_at) FROM stdin;
\.


--
-- Data for Name: llm_agent; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_agent (id, code, name, description, status, current_version_id, created_by, created_at, updated_by, updated_at) FROM stdin;
386025640924680192	default	默认助手	通用对话助手，不限制工具与知识空间	1	386025640970817536	0	2026-12-01 05:28:04.808213+00	0	2026-12-01 05:28:04.822223+00
386025641025343488	llm-wiki	知识库助手	基于调用者可见空间检索知识库并返回引用	1	386025641050509312	0	2026-12-01 05:28:04.831032+00	0	2026-12-01 05:28:04.842716+00
\.


--
-- Data for Name: llm_agent_version; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_agent_version (id, agent_id, version_no, prompt_version_id, tool_whitelist, kb_space_ids, model_config, status, published_by, published_at, created_by, created_at) FROM stdin;
386025640970817536	386025640924680192	1	386025640891125760	\N	\N	{}	1	0	2026-12-01 05:28:04.822223+00	0	2026-12-01 05:28:04.811625+00
386025641050509312	386025641025343488	1	386025640891125760	["kb.search", "memory.save", "memory.search"]	\N	{}	1	0	2026-12-01 05:28:04.842716+00	0	2026-12-01 05:28:04.833347+00
\.


--
-- Data for Name: llm_conversation; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_conversation (id, user_id, title, next_seq, last_message_at, created_at, updated_at, agent_id) FROM stdin;
\.


--
-- Data for Name: llm_memory; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_memory (id, scope_kind, scope_id, kind, content, source_message_id, importance, status, expires_at, created_at, updated_at, source, confidence, dedupe_key, superseded_by) FROM stdin;
\.


--
-- Data for Name: llm_memory_embedding; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_memory_embedding (memory_id, model, dimension, embedding, updated_at) FROM stdin;
\.


--
-- Data for Name: llm_message; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_message (id, conversation_id, seq, role, content, created_at) FROM stdin;
\.


--
-- Data for Name: llm_message_attachment; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_message_attachment (id, conversation_id, message_id, file_id, name, mime, size, path, sort, batch_id, created_at) FROM stdin;
\.


--
-- Data for Name: llm_run; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_run (id, conversation_id, user_id, status, stop_reason, step_count, tool_call_count, input_tokens, output_tokens, max_steps, max_tool_calls, deadline_at, cancel_requested, lease_owner, lease_until, attempt, max_attempts, run_after, last_error, version, created_at, updated_at, dept_id, cost_micros, trace_id, started_at, finished_at, prompt_version_id, agent_id, agent_version_id) FROM stdin;
\.


--
-- Data for Name: llm_run_step; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_run_step (id, run_id, seq, kind, status, request, response, error, model, input_tokens, output_tokens, latency_ms, created_at, cost_micros, first_token_ms, context_meta) FROM stdin;
\.


--
-- Data for Name: llm_usage_daily; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.llm_usage_daily (user_id, dept_id, day, model, calls, input_tokens, output_tokens, cost_micros, updated_at) FROM stdin;
\.


--
-- Data for Name: sys_config; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_config (id, config_key, config_name, config_value, remark, status, created_at, updated_at) FROM stdin;
\.


--
-- Data for Name: sys_dept; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_dept (id, pid, name, sort, leader, status, created_at, updated_at, ancestors, dept_type) FROM stdin;
234599166771331073	\N	总部	0	\N	1	2026-11-23 06:07:57.716442+00	2026-11-23 06:07:57.716442+00	0	group
383176080913207296	234599166771331073	销售部	0	\N	1	2026-11-23 08:44:56.753009+00	2026-11-23 08:44:56.753009+00	0,234599166771331073	department
383176145723592704	234599166771331073	人力资源	0	\N	1	2026-11-23 08:45:12.201599+00	2026-11-23 08:45:12.201599+00	0,234599166771331073	department
900101	234599166771331073	财务部	30	财务总监	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00	0,234599166771331073	department
900102	383176080913207296	华东销售部	10	销售经理	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00	0,234599166771331073,383176080913207296	team
900103	383176080913207296	华南销售部	20	销售经理	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00	0,234599166771331073,383176080913207296	team
\.


--
-- Data for Name: sys_dict_item; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_dict_item (id, type_id, label, value, sort, status, remark, created_at, updated_at) FROM stdin;
234599166772117531	234599166771986443	集团	group	1	1	\N	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166772117532	234599166771986443	部门	department	2	1	\N	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166772117533	234599166771986443	项目	project	3	1	\N	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166772117534	234599166771986443	小组	team	4	1	\N	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166772117505	234599166771986433	女	0	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117506	234599166771986433	男	1	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117507	234599166771986434	启用	1	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117508	234599166771986434	禁用	0	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117509	234599166771986435	目录	dir	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117510	234599166771986435	菜单	menu	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117511	234599166771986435	按钮	button	3	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117512	234599166771986436	仅大模型	llm	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117513	234599166771986436	仅接口	api	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117514	234599166771986436	两者	both	3	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117515	234599166771986437	全部数据	all	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117516	234599166771986437	本部门	dept	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117517	234599166771986437	本部门及以下	dept_and_children	3	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117518	234599166771986437	本人	self	4	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117519	234599166771986437	自定义部门	custom	5	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117520	234599166771986438	是	1	1	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117521	234599166771986438	否	0	2	1	\N	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166772117522	234599166771986439	已注册	registered	1	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117523	234599166771986439	已停用	disabled	2	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117524	234599166771986440	代码注册	macro	1	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117525	234599166771986440	手工接入	manual	2	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117526	234599166771986441	超级管理员	super	1	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117527	234599166771986441	管理员	admin	2	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117528	234599166771986441	普通用户	user	3	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117529	234599166771986442	成功	success	1	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166772117530	234599166771986442	失败	fail	2	1	\N	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
\.


--
-- Data for Name: sys_dict_type; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_dict_type (id, code, name, status, remark, created_at, updated_at) FROM stdin;
234599166771986433	gender	性别	1	用户性别	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986434	common_status	通用状态	1	启用 / 禁用	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986435	menu_type	菜单类型	1	目录 / 菜单 / 按钮	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986436	tool_exposure	工具暴露面	1	大模型 / 接口 / 两者	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986437	data_scope	数据权限范围	1	角色可访问的数据范围	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986438	yes_no	是否	1	通用是 / 否	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771986439	tool_status	工具状态	1	工具注册与停用状态	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166771986440	tool_source	工具来源	1	代码宏注册 / 手工接入	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166771986441	role_code	内置角色	1	系统内置角色编码	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166771986442	log_status	日志状态	1	登录 / 操作日志结果	2026-11-23 05:00:52.841502+00	2026-11-23 05:00:52.841502+00
234599166771986443	dept_type	部门类型	1	集团 / 部门 / 项目 / 小组	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
\.


--
-- Data for Name: sys_file; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_file (id, storage_id, content_hash, name, ext, mime, size, dept_id, create_by, create_time, update_by, update_time) FROM stdin;
\.


--
-- Data for Name: sys_login_log; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_login_log (id, user_id, user_name, ip, user_agent, status, message, login_time, dept_id, create_by) FROM stdin;
\.


--
-- Data for Name: sys_menu; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_menu (id, pid, type, name, title, path, component_path, icon, sort, tool_id, meta, status, created_at, updated_at) FROM stdin;
234599166771855384	234599166771855369	button	accountResetPassword	重置密码	\N	\N	\N	4	234599166771724301	{}	1	2026-11-23 07:51:23.935246+00	2026-11-23 07:51:23.935246+00
234599166771855395	234599166771855363	menu	toolSetting	工具设置	/setting/tool	/setting/tool/index.vue	icon-park-outline:tool	4	\N	{}	1	2026-11-23 12:34:31.056017+00	2026-11-23 12:34:31.056017+00
234599166771855396	234599166771855395	button	toolQuery	查询工具	\N	\N	\N	1	234599166771724310	{}	1	2026-11-23 12:34:31.056017+00	2026-11-23 12:34:31.056017+00
234599166771855397	234599166771855395	button	toolStatus	启停工具	\N	\N	\N	2	234599166771724311	{}	1	2026-11-23 12:34:31.056017+00	2026-11-23 12:34:31.056017+00
234599166771855398	234599166771855395	button	toolDelete	删除工具	\N	\N	\N	3	234599166771724312	{}	1	2026-11-23 12:34:31.056017+00	2026-11-23 12:34:31.056017+00
234599166771855399	234599166771855395	button	toolTest	在线测试	\N	\N	\N	4	234599166771724313	{}	1	2026-11-23 12:34:31.056017+00	2026-11-23 12:34:31.056017+00
383270155817455617	234599166771855363	menu	fileSetting	文件管理	/setting/file	/setting/file/index.vue	icon-park-outline:file-text	7	\N	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455618	383270155817455617	button	fileUpload	上传文件	\N	\N	\N	1	383250061066375170	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455619	383270155817455617	button	fileDelete	删除文件	\N	\N	\N	2	383250061066375173	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455620	383270155817455617	button	storageCreate	新增存储连接	\N	\N	\N	3	383250061066375176	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455621	383270155817455617	button	storageUpdate	编辑存储连接	\N	\N	\N	4	383250061066375177	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455622	383270155817455617	button	storageDelete	删除存储连接	\N	\N	\N	5	383250061066375178	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455623	383270155817455617	button	storageDefault	设为默认连接	\N	\N	\N	6	383250061066375179	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
383270155817455624	383270155817455617	button	storageTest	测试连接	\N	\N	\N	7	383250061066375180	{}	1	2026-11-23 14:59:24.39463+00	2026-11-23 14:59:24.39463+00
80023	234599166771855395	button	toolDetail	查看工具详情	\N	\N	\N	5	383250061062180865	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80026	383270155817455617	button	storageList	查询存储连接	\N	\N	\N	11	383250061066375174	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80024	383270155817455617	button	fileList	查询文件	\N	\N	\N	9	383250061066375171	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80025	383270155817455617	button	fileDetail	查看文件详情	\N	\N	\N	10	383250061066375172	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80028	80001	button	loginLogQuery	查询登录日志	\N	\N	\N	1	383250061066375168	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80029	80002	button	operLogQuery	查询操作日志	\N	\N	\N	1	383250061066375169	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80013	234599166771855385	button	roleDetail	查看角色	\N	\N	\N	7	383250061041209345	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80012	234599166771855385	button	roleList	查询角色	\N	\N	\N	6	383250061041209344	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80015	234599166771855386	button	deptDetail	查看部门	\N	\N	\N	5	383250061045403649	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80014	234599166771855386	button	deptList	查询部门	\N	\N	\N	4	383250061045403648	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80011	234599166771855369	button	accountDetail	用户详情	\N	\N	\N	5	383250061037015040	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80022	234599166771855370	button	dictItemList	查询字典项	\N	\N	\N	9	383250061062180864	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80020	234599166771855370	button	dictTypeList	查询字典类型	\N	\N	\N	7	383250061057986560	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80021	234599166771855370	button	dictTypeDetail	查看字典类型	\N	\N	\N	8	383250061057986561	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80018	234599166771855371	button	menuList	查询菜单	\N	\N	\N	4	383250061053792256	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80019	234599166771855371	button	menuDetail	查看菜单	\N	\N	\N	5	383250061053792257	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80016	234599166771855400	button	postList	查询岗位	\N	\N	\N	4	383250061049597952	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80017	234599166771855400	button	postDetail	查看岗位	\N	\N	\N	5	383250061049597953	{}	1	2026-11-24 02:42:46.25217+00	2026-11-24 02:42:46.25217+00
80001	383454450771169280	menu	loginLogSetting	登录日志	/setting/log/login	/setting/log/login/index.vue	icon-park-outline:log	8	\N	{}	1	2026-11-24 02:42:46.248512+00	2026-11-24 03:11:24.566053+00
80002	383454450771169280	menu	operLogSetting	操作日志	/setting/log/oper	/setting/log/oper/index.vue	icon-park-outline:log	9	\N	{}	1	2026-11-24 02:42:46.250717+00	2026-11-24 03:11:31.686529+00
81001	234599166771855363	menu	configSetting	配置参数	/setting/config	/setting/config/index.vue	icon-park-outline:setting-two	10	\N	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
81011	81001	button	configList	查询参数	\N	\N	\N	1	383250061066375182	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
81012	81001	button	configDetail	按 key 查询参数	\N	\N	\N	2	383250061066375183	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
81013	81001	button	configCreate	新增参数	\N	\N	\N	3	383250061066375184	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
81014	81001	button	configUpdate	编辑参数	\N	\N	\N	4	383250061066375185	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
81015	81001	button	configDelete	删除参数	\N	\N	\N	5	383250061066375186	{}	1	2026-11-24 03:30:10.572048+00	2026-11-24 03:30:10.572048+00
234599166771855363	\N	dir	setting	系统设置	/setting	\N	icon-park-outline:setting	2	\N	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
383454450771169300	\N	menu	home	首页	/home	/home/index.vue	icon-park-outline:home	0	\N	{"pinTab": true}	1	2026-11-26 14:47:05.757138+00	2026-11-26 14:47:05.757138+00
383454450771169281	383454450771169300	button	chatAssistant	聊天助手	\N	\N	\N	1	383816697469079552	{}	1	2026-11-25 15:41:41.228526+00	2026-11-26 14:47:05.757138+00
234599166771855364	\N	menu	about	关于	/about	/demo/about/index.vue	icon-park-outline:info	4	\N	{"hide": true}	1	2026-11-23 04:20:44.755414+00	2026-11-26 14:58:58.445057+00
383454450771169301	383270155817455617	button	fileRead	读取文件内容	\N	\N	\N	13	384743800813260800	{}	1	2026-11-27 16:37:48.472226+00	2026-11-27 16:37:48.472226+00
383454450771169303	383454450771169300	button	utilCompute	通用计算	\N	\N	\N	2	384743800825843713	{}	1	2026-11-27 16:37:48.472226+00	2026-11-27 16:37:48.472226+00
383454450771169302	383270155817455617	button	fileTextCreate	保存文本文件	\N	\N	\N	14	384743800825843712	{}	1	2026-11-27 16:37:48.472226+00	2026-11-27 16:37:48.472226+00
385302159945764864	385302159895433216	button	promptUpdate	编辑提示词	\N	\N	\N	4	385302159694106624	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159958347776	385302159895433216	button	promptDelete	删除提示词	\N	\N	\N	5	385302159694106625	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
80027	383270155817455617	button	storageDetail	查看存储连接详情	\N	\N	\N	12	383250061066375175	{}	1	2026-11-24 02:42:46.25217+00	2026-11-27 16:39:31.326345+00
385302159895433216	234599166771855363	menu	promptSetting	提示词管理	/setting/prompt	/setting/prompt/index.vue	icon-park-outline:robot	12	\N	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159916404736	385302159895433216	button	promptList	查询提示词	\N	\N	\N	1	385302159681523712	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159928987648	385302159895433216	button	promptGet	查询提示词详情	\N	\N	\N	2	385302159689912320	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159937376256	385302159895433216	button	promptCreate	新增提示词	\N	\N	\N	3	385302159689912321	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159970930688	385302159895433216	button	promptDefault	设为默认	\N	\N	\N	6	385302159698300928	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159983513600	385302159895433216	button	promptStatus	启停提示词	\N	\N	\N	7	385302159698300929	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159987707904	385302159895433216	button	promptRollback	回滚版本	\N	\N	\N	8	385302159702495232	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302159996096512	385302159895433216	button	promptPreview	预览提示词	\N	\N	\N	9	385302159702495233	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
385302160004485120	385302159895433216	button	promptEval	运行评测	\N	\N	\N	10	385302159706689536	{}	1	2026-11-29 05:33:13.483665+00	2026-11-29 05:33:13.483665+00
386012601437523968	\N	dir	knowledge	知识库	/knowledge	\N	icon-park-outline:book-one	20	\N	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
234599166771855385	234599166771855363	menu	roleSetting	角色管理	/setting/role	/setting/role/index.vue	icon-park-outline:permissions	4	\N	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855386	234599166771855363	menu	deptSetting	部门管理	/setting/dept	/setting/dept/index.vue	icon-park-outline:tree-list	5	\N	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855387	234599166771855385	button	roleCreate	新增角色	\N	\N	\N	1	234599166771724305	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855388	234599166771855385	button	roleUpdate	编辑角色	\N	\N	\N	2	234599166771724306	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855389	234599166771855385	button	roleDelete	删除角色	\N	\N	\N	3	234599166771724307	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855369	234599166771855363	menu	accountSetting	用户设置	/setting/account	/setting/account/index.vue	icon-park-outline:every-user	1	\N	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855370	234599166771855363	menu	dictionarySetting	字典设置	/setting/dictionary	/setting/dictionary/index.vue	icon-park-outline:book-one	2	\N	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855371	234599166771855363	menu	menuSetting	菜单设置	/setting/menu	/setting/menu/index.vue	icon-park-outline:application-menu	3	\N	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855372	234599166771855369	button	accountCreate	新增用户	\N	\N	\N	1	234599166771724289	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855373	234599166771855369	button	accountUpdate	编辑用户	\N	\N	\N	2	234599166771724290	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855374	234599166771855369	button	accountDelete	删除用户	\N	\N	\N	3	234599166771724291	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855375	234599166771855370	button	dictTypeCreate	新增字典类型	\N	\N	\N	1	234599166771724295	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855376	234599166771855370	button	dictTypeUpdate	编辑字典类型	\N	\N	\N	2	234599166771724296	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855377	234599166771855370	button	dictTypeDelete	删除字典类型	\N	\N	\N	3	234599166771724297	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855378	234599166771855370	button	dictItemCreate	新增字典项	\N	\N	\N	4	234599166771724298	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855379	234599166771855370	button	dictItemUpdate	编辑字典项	\N	\N	\N	5	234599166771724299	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855380	234599166771855370	button	dictItemDelete	删除字典项	\N	\N	\N	6	234599166771724300	{}	1	2026-11-23 04:53:42.030453+00	2026-11-23 04:53:42.030453+00
234599166771855381	234599166771855371	button	menuCreate	新增菜单	\N	\N	\N	1	234599166771724292	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855382	234599166771855371	button	menuUpdate	编辑菜单	\N	\N	\N	2	234599166771724293	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855383	234599166771855371	button	menuDelete	删除菜单	\N	\N	\N	3	234599166771724294	{}	1	2026-11-23 04:20:44.755414+00	2026-11-23 04:20:44.755414+00
234599166771855390	234599166771855385	button	roleGrant	配置授权	\N	\N	\N	4	234599166771724308	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855391	234599166771855385	button	roleDataScope	配置数据范围	\N	\N	\N	5	234599166771724309	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855392	234599166771855386	button	deptCreate	新增部门	\N	\N	\N	1	234599166771724302	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855393	234599166771855386	button	deptUpdate	编辑部门	\N	\N	\N	2	234599166771724303	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855394	234599166771855386	button	deptDelete	删除部门	\N	\N	\N	3	234599166771724304	{}	1	2026-11-23 08:18:56.029546+00	2026-11-23 08:18:56.029546+00
234599166771855400	234599166771855363	menu	postSetting	岗位管理	/setting/post	/setting/post/index.vue	icon-park-outline:id-card	6	\N	{}	1	2026-11-23 13:00:53.393928+00	2026-11-23 13:00:53.393928+00
234599166771855401	234599166771855400	button	postCreate	新增岗位	\N	\N	\N	1	234599166771724314	{}	1	2026-11-23 13:00:53.393928+00	2026-11-23 13:00:53.393928+00
234599166771855402	234599166771855400	button	postUpdate	编辑岗位	\N	\N	\N	2	234599166771724315	{}	1	2026-11-23 13:00:53.393928+00	2026-11-23 13:00:53.393928+00
234599166771855403	234599166771855400	button	postDelete	删除岗位	\N	\N	\N	3	234599166771724316	{}	1	2026-11-23 13:00:53.393928+00	2026-11-23 13:00:53.393928+00
383270155817455616	234599166771855369	button	accountList	用户列表	\N	\N	\N	0	383250061028626432	{}	1	2026-11-23 14:58:46.040383+00	2026-11-23 14:59:03.098364+00
383270155817455625	383270155817455617	button	storageSettings	上传配置	\N	\N	\N	8	383250061066375181	{}	1	2026-11-23 15:24:24.535491+00	2026-11-23 15:24:24.535491+00
383454450771169280	\N	dir	monitoringManagement	监控管理	/monit/management	\N	icon-park-outline:rabbit-zodiac	2	\N	{}	1	2026-11-24 03:11:05.305032+00	2026-11-24 03:11:05.305032+00
82001	234599166771855363	menu	messageSetting	消息推送	/setting/message	/setting/message/index.vue	icon-park-outline:send	11	\N	{}	1	2026-11-24 10:42:51.17267+00	2026-11-24 10:42:51.17267+00
82011	82001	button	messagePush	发送消息	\N	\N	\N	1	383512613696442369	{}	1	2026-11-24 10:42:51.17267+00	2026-11-24 10:42:51.17267+00
383454450771169282	383454450771169300	button	userSelfInfo	本人信息	\N	\N	\N	2	383816697469079553	{}	1	2026-11-26 03:56:03.027869+00	2026-11-26 14:47:05.757138+00
383454450771169304	383454450771169280	menu	onlineSetting	在线用户	/setting/online	/setting/online/index.vue	icon-park-outline:people	10	\N	{}	1	2026-11-28 13:18:04.449628+00	2026-11-28 13:18:04.449628+00
383454450771169306	383454450771169304	button	onlineKick	强制下线	\N	\N	\N	2	385056636764557312	{}	1	2026-11-28 13:18:04.449628+00	2026-11-28 13:18:04.449628+00
383454450771169305	383454450771169304	button	onlineList	查询在线用户	\N	\N	\N	1	385056636760363008	{}	1	2026-11-28 13:18:04.449628+00	2026-11-28 13:18:04.449628+00
386012601450106880	386012601437523968	menu	knowledgeLibrary	知识库管理	/knowledge/library	/knowledge/index.vue	\N	1	\N	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601466884096	386012601450106880	button	kbRead	查看知识库	\N	\N	\N	1	386012601143922688	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601479467008	386012601450106880	button	kbAsk	检索知识库	\N	\N	\N	2	386012601152311296	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601487855616	386012601450106880	button	kbDocCreate	新建文档	\N	\N	\N	3	386012601156505600	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601500438528	386012601450106880	button	kbDocUpdate	编辑文档	\N	\N	\N	4	386012601160699904	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601508827136	386012601450106880	button	kbDocDelete	删除文档	\N	\N	\N	5	386012601160699905	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601517215744	386012601450106880	button	kbFolderManage	目录管理	\N	\N	\N	6	386012601164894208	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601525604352	386012601450106880	button	kbSummaryEdit	编辑目录概要	\N	\N	\N	7	386012601164894209	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601533992960	386012601450106880	button	kbIngest	上传入库	\N	\N	\N	8	386012601169088512	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601542381568	386012601450106880	button	kbSpaceManage	空间管理	\N	\N	\N	9	386012601173282816	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
386012601550770176	386012601450106880	button	kbGrantManage	授权管理	\N	\N	\N	10	386012601173282817	{}	1	2026-12-01 04:36:15.949676+00	2026-12-01 04:36:15.949676+00
\.


--
-- Data for Name: sys_oper_log; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_oper_log (id, user_id, module, action, method, path, params, result, cost_ms, oper_time, dept_id, create_by) FROM stdin;
\.


--
-- Data for Name: sys_post; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_post (id, name, description, sort, status, created_at, updated_at) FROM stdin;
384719452014514176	销售部CEO	销售部总体业务负责	1	1	2026-11-27 14:57:45.103474+00	2026-11-27 14:57:45.103474+00
385375347404836864	QA验收岗位-1129-182322	负责账号治理与系统配置巡检（端到端验收自动化创建）	9	1	2026-11-29 10:24:02.751807+00	2026-11-29 10:24:02.751807+00
1	系统管理员	负责账号、角色、部门与岗位的日常维护，处理权限申请与操作审计，按 ITIL 流程管理事件、变更与服务目录，保证后台账号安全与变更可追溯。	1	1	2026-11-23 13:00:53.393928+00	2026-11-29 13:02:11.239424+00
385415145297416192	后端架构师	负责服务端架构设计、接口契约与数据模型评审，评估事务边界、缓存与失败重试策略，为高并发场景给出可回滚的技术方案。	101	1	2026-11-29 13:02:11.30741+00	2026-11-29 13:02:11.30741+00
385415145628766208	前端开发者	负责后台管理页面的组件实现与交互状态设计，覆盖加载、空数据与错误态，遵循现有设计规范并控制首屏性能。	102	1	2026-11-29 13:02:11.386656+00	2026-11-29 13:02:11.386656+00
385415145985282048	API 测试工程师	负责接口功能、契约与安全测试，设计正向、异常、边界与越权用例，覆盖限流与幂等场景，并把测试接入持续集成。	103	1	2026-11-29 13:02:11.471188+00	2026-11-29 13:02:11.471188+00
385415146211774464	应用安全工程师	负责威胁建模与安全代码审查，识别认证、授权、输入校验与数据暴露风险，输出可验证的安全需求与修复建议。	104	1	2026-11-29 13:02:11.525259+00	2026-11-29 13:02:11.525259+00
385415146455044096	DevOps 工程师	负责发布流水线、环境配置与生产变更管理，保证每次发布可灰度和回滚，并为关键链路补齐监控告警与故障预案。	105	1	2026-11-29 13:02:11.583166+00	2026-11-29 13:02:11.583166+00
385415146769616896	产品经理	负责需求收敛、目标与指标定义、范围取舍与发布计划，把模糊诉求转成可验收的问题陈述，并按价值与成本排优先级。	106	1	2026-11-29 13:02:11.657733+00	2026-11-29 13:02:11.657733+00
385415146979332096	技术文档工程师	负责把系统配置与运维流程写成可执行文档，维护术语一致、步骤可复现，并对示例中的敏感信息做脱敏。	107	1	2026-11-29 13:02:11.707972+00	2026-11-29 13:02:11.707972+00
385415147214213120	数据工程师	负责数据管线的采集、清洗与入仓，保证任务幂等、可观测与 schema 契约稳定，为报表和分析提供可信数据。	108	1	2026-11-29 13:02:11.763958+00	2026-11-29 13:02:11.763958+00
385415147461677056	数据库优化师	负责慢查询分析、索引设计与表结构演进，评估锁与写入成本，为大表变更提供可回滚的迁移步骤。	109	1	2026-11-29 13:02:11.822901+00	2026-11-29 13:02:11.822901+00
385415147797221376	代码审查员	负责审查改动的正确性、安全性与可维护性，优先指出会导致错误、越权或数据不一致的问题，并给出可执行的修改建议。	110	1	2026-11-29 13:02:11.902708+00	2026-11-29 13:02:11.902708+00
385415148115988480	提示词工程师	负责提示词结构、变量约束与评测基线，控制上下文预算，用版本与回归评测验证模型行为变化。	111	1	2026-11-29 13:02:11.978939+00	2026-11-29 13:02:11.978939+00
901001	簿记与财务总监	负责总账与明细账维护、月度结账、科目对账和内部控制，确保凭证真实完整、账实相符并满足审计要求。	201	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901002	财务分析师	负责财务分析、三表联动建模、差异归因与敏感性分析，为经营决策提供可追溯的财务模型和结论。	202	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901003	财务预测师	负责财务预测与滚动预测，维护收入、成本与现金流预测模型，跟踪预测准确率并输出情景预测结论。	203	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901004	FP&A 分析师	负责经营分析、预算编制与管理报表，作为业务伙伴跟踪计划执行，输出经营分析结论与改进建议。	204	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901005	财务反欺诈检测师	负责财务反欺诈与舞弊风险监测，识别异常交易与可疑报销，组织调查并完善防控规则。	205	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901006	港股合规审查员	负责港股上市公司合规审查，对照联交所上市规则检查信息披露、关联交易与持牌合规要求。	206	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901007	投资研究员	负责投资研究与尽职调查，覆盖投资标的的商业模式、估值判断与风险清单，输出研究结论。	207	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901008	发票管理员	负责发票与票据全流程管理，处理开票、收票、报销与应收应付核对，保证票据合规与账务一致。	208	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901009	税务策略师	负责税务策略与纳税合规，评估税收优惠、转让定价与税务风险，输出可执行的税筹方案。	209	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901010	销售经理	负责销售部门经营管理，跟踪销售收入、费用与预算执行，组织部门财务分析与差异改进。	210	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
901011	人力资源经理	负责人力资源部门管理，跟踪人工成本与费用预算执行，组织部门财务分析并控制成本偏差。	211	1	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
\.


--
-- Data for Name: sys_prompt; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_prompt (id, code, name, description, system_content, user_content, custom_variables, status, is_default, version_no, created_by, updated_by, created_at, updated_at, post_id, tool_whitelist) FROM stdin;
386025640878542848	default	默认助手	系统初始化提示词	你是企业智能助手，请基于可用工具与知识库回答问题；不确定时明确说明，不要编造来源。		{}	1	f	1	\N	\N	2026-12-01 05:28:04.795342+00	2026-12-01 05:28:04.795342+00	\N	\N
\.


--
-- Data for Name: sys_prompt_eval; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_prompt_eval (id, prompt_id, prompt_version_id, version_no, status, total, passed, pass_rate, baseline_pass_rate, input_tokens, output_tokens, cost_micros, provider, model, report, created_by, created_at) FROM stdin;
\.


--
-- Data for Name: sys_prompt_history; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_prompt_history (id, prompt_id, version_no, action, snapshot, operator_user_id, remark, created_at) FROM stdin;
386025640891125760	386025640878542848	1	create	{"code": "default", "name": "默认助手", "postId": null, "status": 1, "isDefault": false, "versionNo": 1, "description": "系统初始化提示词", "userContent": "", "systemContent": "你是企业智能助手，请基于可用工具与知识库回答问题；不确定时明确说明，不要编造来源。", "toolWhitelist": null, "customVariables": {}}	\N	\N	2026-12-01 05:28:04.795342+00
\.


--
-- Data for Name: sys_role; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_role (id, code, name, data_scope, status, remark, created_at, updated_at) FROM stdin;
234599166771593217	super	超级管理员	all	1	内置角色，拥有全部授权	2026-11-23 04:20:44.736309+00	2026-11-23 04:20:44.736309+00
234599166771593219	user	普通用户	self	1	内置角色	2026-11-23 04:20:44.736309+00	2026-11-23 13:44:08.326173+00
234599166771593218	admin	管理员	dept_and_children	1	\N	2026-11-23 04:20:44.736309+00	2026-11-29 07:44:41.701092+00
903001	finance_director	财务总监	all	1	财务模块：全公司财务数据只读	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
903002	finance_analyst	财务分析师	all	1	财务模块：全公司财务数据只读	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
903003	sales_manager	销售经理	dept_and_children	1	财务模块：本部门及下属部门	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
903004	hr_manager	人力资源经理	dept	1	财务模块：本部门	2026-11-29 14:44:07.225093+00	2026-11-29 14:44:07.225093+00
\.


--
-- Data for Name: sys_role_dept; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_role_dept (role_id, dept_id) FROM stdin;
\.


--
-- Data for Name: sys_role_menu; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_role_menu (role_id, menu_id) FROM stdin;
234599166771593218	80001
234599166771593218	80002
234599166771593218	81001
234599166771593218	234599166771855363
234599166771593218	234599166771855369
234599166771593218	234599166771855370
234599166771593218	234599166771855386
234599166771593218	383270155817455617
234599166771593218	383454450771169280
234599166771593218	383454450771169300
234599166771593218	383454450771169304
234599166771593218	385302159895433216
\.


--
-- Data for Name: sys_role_tool; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_role_tool (role_id, tool_id) FROM stdin;
903001	385440582450941952
903001	385440582459330560
903001	385440582463524864
903001	385440582467719168
903001	385440582471913472
903002	385440582450941952
903002	385440582459330560
903002	385440582463524864
903002	385440582467719168
903002	385440582471913472
903003	385440582459330560
903003	385440582471913472
903004	385440582459330560
903004	385440582471913472
903001	383816697469079553
903001	383816697469079552
903002	383816697469079553
903002	383816697469079552
903003	383816697469079553
903003	383816697469079552
903004	383816697469079553
903004	383816697469079552
234599166771593218	234599166771724289
234599166771593218	234599166771724290
234599166771593218	234599166771724291
234599166771593218	234599166771724301
234599166771593218	234599166771724302
234599166771593218	234599166771724303
234599166771593218	234599166771724304
234599166771593218	383250061028626432
234599166771593218	383250061037015040
234599166771593218	383250061045403648
234599166771593218	383250061045403649
234599166771593218	383250061049597952
234599166771593218	383250061049597953
234599166771593218	383250061057986560
234599166771593218	383250061057986561
234599166771593218	383250061062180864
234599166771593218	383250061066375168
234599166771593218	383250061066375169
234599166771593218	383250061066375170
234599166771593218	383250061066375171
234599166771593218	383250061066375172
234599166771593218	383250061066375173
234599166771593218	383250061066375174
234599166771593218	383250061066375175
234599166771593218	383250061066375176
234599166771593218	383250061066375177
234599166771593218	383250061066375178
234599166771593218	383250061066375179
234599166771593218	383250061066375180
234599166771593218	383250061066375181
234599166771593218	383250061066375182
234599166771593218	383816697469079552
234599166771593218	383816697469079553
234599166771593218	384743800825843713
234599166771593218	385056636760363008
234599166771593218	385056636764557312
234599166771593218	385302159681523712
234599166771593218	385302159689912320
\.


--
-- Data for Name: sys_storage; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_storage (id, name, driver, root_path, endpoint, region, bucket, access_key, secret_key, is_default, status, remark, created_at, updated_at) FROM stdin;
383270317205884928	本地存储	local	data/files	\N	\N	\N	\N	\N	f	1	系统初始化创建的本地存储连接	2026-11-23 14:59:24.442224+00	2026-11-23 14:59:24.444428+00
383271821493014528	Minio	s3	\N	http://wslpc:9000	us-east-1	lingo-mesh	YC9mfu3uuOWRArqHLNZD	Bhl6kqsYMh2Mlj44tBKjN5FM7RJNlDyo3f8vdHuZ	t	1	\N	2026-11-23 15:05:23.092476+00	2026-11-23 15:05:28.153285+00
\.


--
-- Data for Name: sys_storage_setting; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_storage_setting (id, max_upload_mb, update_by, updated_at) FROM stdin;
1	10	\N	2026-11-23 15:24:24.565394+00
\.


--
-- Data for Name: sys_tool; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_tool (id, name, description, input_schema, output_schema, exposure, route, source, version, status, created_at, updated_at, super_only) FROM stdin;
234599166771724310	tool.list	按功能模块分组分页查询工具清单（按名称 / 暴露面 / 状态筛选）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": ["registered", "disabled"], "type": "string"}, "keyword": {"type": "string"}, "exposure": {"enum": ["llm", "api", "both"], "type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724312	tool.delete	删除已停用且无按钮引用的工具	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724313	tool.test	在线调用测试指定工具	{"type": "object", "required": ["name"], "properties": {"name": {"type": "string"}, "params": {"type": "object"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
384743800813260800	file.read	读取文本文件内容（offset 与 limit 为字符数，默认 4000、上限 12000；返回 nextOffset 供续读；非文本或超过 8MB 拒绝）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "limit": {"type": "integer", "maximum": 12000, "minimum": 1}, "offset": {"type": "integer", "minimum": 0}}}	{"type": "object", "properties": {"id": {"type": "string"}, "mime": {"type": ["string", "null"]}, "name": {"type": "string"}, "size": {"type": "integer"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}, "content": {"type": "string"}, "encoding": {"type": "string"}, "truncated": {"type": "boolean"}, "nextOffset": {"type": ["integer", "null"]}, "totalChars": {"type": "integer"}}}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
383250061066375177	storage.update	编辑存储连接（secretKey 留空表示保持原值）	{"type": "object", "required": ["id", "name", "driver"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "bucket": {"type": "string"}, "driver": {"enum": ["local", "s3"], "type": "string"}, "region": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "endpoint": {"type": "string"}, "rootPath": {"type": "string"}, "accessKey": {"type": "string"}, "secretKey": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
385302159694106625	prompt.delete	删除提示词主表（历史与运行锚点保留）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385056636764557312	online.kick	强制指定用户下线（提升令牌版本使该用户全部令牌失效，并断开其全部实时连接）	{"type": "object", "required": ["userId"], "properties": {"userId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-28 13:17:36.204862+00	2026-12-01 09:46:53.194989+00	f
234599166771724289	user.create	新增用户账号	{"type": "object", "required": ["userName", "password", "deptId", "postId"], "properties": {"tel": {"type": "string"}, "email": {"type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "gender": {"type": "integer"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "remark": {"type": "string"}, "status": {"type": "integer"}, "roleIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "nickname": {"type": "string"}, "password": {"type": "string"}, "userName": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724290	user.update	编辑用户信息	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "tel": {"type": "string"}, "email": {"type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "gender": {"type": "integer"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "remark": {"type": "string"}, "status": {"type": "integer"}, "roleIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "nickname": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724291	user.delete	删除用户账号	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
385302159698300929	prompt.status	启用 / 停用提示词（停用默认项时同步取消默认）	{"type": "object", "required": ["id", "status"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159702495232	prompt.rollback	回滚到指定版本（复制旧快照为新版本）	{"type": "object", "required": ["id", "versionNo"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "versionNo": {"type": "integer"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159702495233	prompt.preview	渲染预览提示词（复用后端渲染器，返回 token 估算）	{"type": "object", "properties": {"userContent": {"type": "string"}, "systemContent": {"type": "string"}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
386012601143922688	kb.read	查看知识库空间、目录与文档（按调用者可见空间过滤）	{"type": "object", "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
234599166771724293	menu.update	编辑菜单节点	{"type": "object", "required": ["id", "type", "name", "title"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "icon": {"type": "string"}, "meta": {"type": "object"}, "name": {"type": "string"}, "path": {"type": "string"}, "order": {"type": "integer"}, "title": {"type": "string"}, "status": {"type": "integer"}, "toolId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "componentPath": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724301	user.reset_password	重置用户登录密码	{"type": "object", "required": ["id", "password"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "password": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 07:51:23.933253+00	2026-12-01 09:46:53.194989+00	f
234599166771724302	dept.create	新增部门节点	{"type": "object", "required": ["name", "deptType"], "properties": {"pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "leader": {"type": "string"}, "status": {"type": "integer"}, "deptType": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724303	dept.update	编辑部门节点	{"type": "object", "required": ["id", "name", "deptType"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "leader": {"type": "string"}, "status": {"type": "integer"}, "deptType": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724304	dept.delete	删除部门节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724295	dict.type.create	新增字典类型	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724296	dict.type.update	编辑字典类型	{"type": "object", "required": ["id", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724297	dict.type.delete	删除字典类型	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
385302159698300928	prompt.default	设为默认提示词（事务内清空其它默认，并校验评测门禁）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
234599166771724294	menu.delete	删除菜单节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724314	post.create	新增岗位	{"type": "object", "required": ["name", "description"], "properties": {"name": {"type": "string"}, "sort": {"type": "integer"}, "status": {"type": "integer"}, "description": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724315	post.update	编辑岗位	{"type": "object", "required": ["id", "name", "description"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "status": {"type": "integer"}, "description": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724316	post.delete	删除岗位	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724300	dict.item.delete	删除字典项	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724309	role.data_scope	配置角色数据范围	{"type": "object", "required": ["id", "dataScope"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "deptIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "dataScope": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724311	tool.status	启停工具	{"type": "object", "required": ["id", "status"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": ["registered", "disabled"], "type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724292	menu.create	新增菜单节点	{"type": "object", "required": ["type", "name", "title"], "properties": {"pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "icon": {"type": "string"}, "meta": {"type": "object"}, "name": {"type": "string"}, "path": {"type": "string"}, "type": {"enum": ["dir", "menu", "button"], "type": "string"}, "order": {"type": "integer"}, "title": {"type": "string"}, "status": {"type": "integer"}, "toolId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "componentPath": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724305	role.create	新增角色	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "dataScope": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724306	role.update	编辑角色	{"type": "object", "required": ["id", "code", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724307	role.delete	删除角色	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724308	role.grant	配置角色菜单与工具授权（整组覆盖，提交空数组表示清空）	{"type": "object", "required": ["id", "menuIds", "toolIds"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "menuIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "toolIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
383250061028626432	user.list	分页查询用户（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383816697469079553	user.me	查询调用者本人的账号信息（部门、岗位、角色）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-26 03:56:03.027869+00	2026-12-01 09:46:53.194989+00	f
383250061053792257	menu.get	按 id 查询菜单节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061057986561	dict.type.get	按 id 查询字典类型	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
386012601152311296	kb.ask	在对话中检索知识库并返回引用（按调用者可见空间过滤）	{"type": "object", "required": ["query"], "properties": {"limit": {"type": "integer", "maximum": 20, "minimum": 1}, "query": {"type": "string"}, "spaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
234599166771724298	dict.item.create	新增字典项	{"type": "object", "required": ["typeId", "label", "value"], "properties": {"sort": {"type": "integer"}, "label": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724299	dict.item.update	编辑字典项	{"type": "object", "required": ["id", "typeId", "label", "value"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "sort": {"type": "integer"}, "label": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
383250061037015040	user.get	按 id 查询用户详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061041209344	role.list	查询调用者可见的角色清单（含授权数量）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061041209345	role.get	按 id 查询角色详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061045403648	dept.list	查询调用者可见的部门树	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061045403649	dept.get	按 id 查询部门详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061049597952	post.list	查询岗位清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061049597953	post.get	按 id 查询岗位详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061053792256	menu.list	查询菜单节点清单（目录 / 菜单 / 按钮）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061057986560	dict.type.list	查询字典类型清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061062180864	dict.item.list	按字典类型 id 或字典编码查询字典项	{"type": "object", "properties": {"code": {"type": "string"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375175	storage.get	按 id 查询存储连接详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375168	log.login.list	分页查询登录日志（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": [0, 1], "type": "integer"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "userName": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375169	log.oper.list	分页查询操作日志（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "action": {"type": "string"}, "module": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "operatorId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375170	file.upload	上传文件（使用 multipart 上传接口，网关仅登记能力）	{"type": "object", "properties": {"storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375171	file.list	分页查询文件（按调用者数据范围收窄）	{"type": "object", "properties": {"mime": {"type": "string"}, "page": {"type": "integer", "minimum": 1}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375172	file.get	按 id 查询文件详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375173	file.delete	删除文件（无其它引用时同时删除存储对象）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375174	storage.list	查询存储连接清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375176	storage.create	新增存储连接	{"type": "object", "required": ["name", "driver"], "properties": {"name": {"type": "string"}, "bucket": {"type": "string"}, "driver": {"enum": ["local", "s3"], "type": "string"}, "region": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "endpoint": {"type": "string"}, "rootPath": {"type": "string"}, "accessKey": {"type": "string"}, "secretKey": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
386012601152311297	kb.search	检索知识库切片并返回引用（按调用者可见空间过滤，引用可回链）	{"type": "object", "required": ["query"], "properties": {"limit": {"type": "integer", "maximum": 20, "minimum": 1}, "query": {"type": "string"}, "spaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
383250061062180865	tool.get	按 id 查询工具详情（含 schema）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
384743800825843712	file.text.create	将文本或 Markdown 内容保存为文件（单文件不超过 1MB；同一上传人相同内容复用已有文件）	{"type": "object", "required": ["name", "content"], "properties": {"mime": {"type": "string"}, "name": {"type": "string"}, "content": {"type": "string"}, "storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	{"type": "object", "properties": {"id": {"type": "string"}, "hash": {"type": "string"}, "mime": {"type": ["string", "null"]}, "name": {"type": "string"}, "size": {"type": "integer"}}}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
383250061066375178	storage.delete	删除存储连接（默认连接或仍有文件引用时拒绝）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375179	storage.set_default	设为默认存储连接	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375180	storage.test	测试存储连接连通性	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375181	storage.settings.update	修改全局上传设置（单文件上限，单位 MB，全部存储连接共用）	{"type": "object", "required": ["maxUploadMb"], "properties": {"maxUploadMb": {"type": "integer", "maximum": 1024, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 15:24:24.535491+00	2026-12-01 09:46:53.194989+00	f
383250061066375182	config.list	分页查询配置参数（按参数键 / 名称筛选）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375183	config.get	按 key 查询启用中的配置参数（读取命中缓存）	{"type": "object", "required": ["key"], "properties": {"key": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375184	config.create	新增配置参数（参数键唯一且创建后不可修改）	{"type": "object", "required": ["key", "name"], "properties": {"key": {"type": "string"}, "name": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375186	config.delete	删除配置参数（同时使该键缓存失效）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375185	config.update	编辑配置参数（写成功后使该键缓存失效）	{"type": "object", "required": ["id", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383512613696442369	message.push	向在线用户推送系统通知（全部在线或指定多个用户，经实时通道 system.notice 下发）	{"type": "object", "required": ["scope", "title", "content"], "properties": {"type": {"enum": [0, 1, 2], "type": "integer"}, "level": {"enum": ["info", "success", "warning", "error"], "type": "string"}, "scope": {"enum": ["all", "users"], "type": "string"}, "title": {"type": "string"}, "content": {"type": "string"}, "userIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 10:42:51.17267+00	2026-12-01 09:46:53.194989+00	f
383816697469079552	llm.chat	与大模型对话（经实时通道 chat.message 发起，按 requestId 流式回填 chat.delta / chat.done；conversationId 缺省时新建会话并通过 chat.started 下发 id）	{"type": "object", "required": ["content"], "properties": {"content": {"type": "string"}, "conversationId": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-25 03:10:31.642743+00	2026-12-01 09:46:53.194989+00	f
385302159681523712	prompt.list	查询提示词清单（按名称 / 编码与状态筛选）	{"type": "object", "properties": {"status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159689912320	prompt.get	按 id 查询提示词详情与版本历史	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159689912321	prompt.create	新增提示词（生成 v1 与 create 历史）	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "description": {"type": "string"}, "userContent": {"type": "string"}, "systemContent": {"type": "string"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
383512613696442368	ws.push	向在线用户推送实时消息（手动联调：system.notice / system.error / chat.delta / chat.done / chat.error）	{"type": "object", "required": ["scope", "type", "subtype", "data"], "properties": {"data": {"type": "object"}, "type": {"enum": ["system", "chat"], "type": "string"}, "scope": {"enum": ["all", "user"], "type": "string"}, "userId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "subtype": {"enum": ["system.notice", "system.error", "chat.delta", "chat.done", "chat.error"], "type": "string"}}}	\N	both	\N	macro	0.1.0	disabled	2026-11-24 07:02:12.422165+00	2026-12-01 09:46:53.194989+00	t
385302159694106624	prompt.update	编辑提示词（body 带 versionNo 乐观锁，生成新版本）	{"type": "object", "required": ["id", "name", "versionNo"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "versionNo": {"type": "integer"}, "description": {"type": "string"}, "userContent": {"type": "string"}, "systemContent": {"type": "string"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159706689536	prompt.eval	对提示词当前版本运行显式评测并归档报告	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
386012601156505600	kb.doc.create	在知识库目录下新建文档记录（正文解析与索引由摄取任务完成）	{"type": "object", "required": ["spaceId", "folderId", "title", "docType"], "properties": {"title": {"type": "string"}, "fileId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "docType": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601160699904	kb.doc.update	更新知识库文档标题与所属目录	{"type": "object", "required": ["spaceId", "docId", "folderId", "title"], "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "title": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601160699905	kb.doc.delete	删除知识库文档并同步切片（需要空间管理等级）	{"type": "object", "required": ["spaceId", "docId"], "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601164894208	kb.folder.manage	新建 / 移动 / 重命名 / 删除知识库目录（需要空间管理等级）	{"type": "object", "required": ["spaceId", "action"], "properties": {"name": {"type": "string"}, "sort": {"type": "integer"}, "action": {"enum": ["create", "update", "delete"], "type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "parentId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601169088512	kb.ingest	上传文件并入库（前端确认后调用；不暴露给大模型，避免静默入库）	{"type": "object", "required": ["spaceId", "folderId", "fileId"], "properties": {"title": {"type": "string"}, "fileId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "docType": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601173282816	kb.space.manage	新建部门 / 公司空间、编辑空间设置与删除空间	{"type": "object", "required": ["action"], "properties": {"name": {"type": "string"}, "action": {"enum": ["create", "update", "status", "delete"], "type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [1, 2], "type": "integer"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceType": {"enum": ["personal", "department", "company"], "type": "string"}, "description": {"type": "string"}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601173282817	kb.grant.manage	查询 / 整体替换知识空间授权（四档累计，角色为唯一授权来源）	{"type": "object", "required": ["spaceId"], "properties": {"grants": {"type": "array", "items": {"type": "object", "required": ["roleId", "grantLevel"], "properties": {"roleId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "grantLevel": {"enum": [1, 2, 3, 4], "type": "integer"}}}}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
385440582450941952	finance.account.list	查询财务科目清单（收入 / 费用两类）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
386024697336303617	agent.publish	发布 Agent 草稿版本或回滚到历史版本（复制为新版本号后发布）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "versionId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
386024697340497920	agent.disable	停用 Agent：阻止新 run，在途 run 继续	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
385440582463524864	finance.voucher.get	按 id 查询财务凭证详情（范围外按不存在返回）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
385440582467719168	finance.budget.list	查询部门预算（按调用者数据范围收窄；金额单位为元）	{"type": "object", "properties": {"deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
386012601164894209	kb.summary.edit	编辑目录概要（llm_wiki 只生成草稿，人工可编辑）	{"type": "object", "required": ["spaceId", "folderId", "summary"], "properties": {"spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "summary": {"type": "string"}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386024697327915008	agent.read	查询 Agent 清单、版本历史与当前发布版本	{"type": "object", "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
386024697336303616	agent.edit	创建 Agent 与草稿版本（不改变当前发布版本）	{"type": "object", "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "code": {"type": "string"}, "name": {"type": "string"}, "kbSpaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "description": {"type": "string"}, "modelConfig": {"type": "object"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "promptVersionId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
385056636760363008	online.list	查询当前节点的实时连接用户（按用户聚合，含连接数、IP、User-Agent 与连接时间）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	api	\N	macro	0.1.0	registered	2026-11-28 13:17:36.204862+00	2026-12-01 09:46:53.194989+00	f
384743800825843713	util.compute	确定性计算与转换工具，op 选择具体操作：time.now / time.to_millis / time.format / calc.eval / json.pointer / regex.extract / regex.replace / codec.base64_encode / codec.base64_decode / codec.url_encode / codec.url_decode / codec.hex_encode / codec.hex_decode / hash.sha256 / uuid.v4	{"type": "object", "required": ["op"], "properties": {"op": {"enum": ["time.now", "time.to_millis", "time.format", "calc.eval", "json.pointer", "regex.extract", "regex.replace", "codec.base64_encode", "codec.base64_decode", "codec.url_encode", "codec.url_decode", "codec.hex_encode", "codec.hex_decode", "hash.sha256", "uuid.v4"], "type": "string"}, "count": {"type": "integer", "maximum": 100, "minimum": 1, "description": "uuid.v4 生成数量，缺省 1"}, "input": {"type": "string", "description": "主输入：表达式、文本、JSON 或毫秒时间戳"}, "format": {"type": "string", "description": "chrono 时间格式串，缺省 %Y-%m-%d %H:%M:%S"}, "pattern": {"type": "string", "description": "正则表达式（regex.* 必填）"}, "pointer": {"type": "string", "description": "RFC 6901 JSON Pointer（json.pointer 必填）"}, "replacement": {"type": "string", "description": "正则替换内容，支持 $1 分组引用"}, "offsetMinutes": {"type": "integer", "maximum": 840, "minimum": -720, "description": "时区偏移分钟，缺省 0（UTC）"}}}	{"type": "object", "description": "结果字段随 op 变化"}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
385440582459330560	finance.voucher.list	分页查询财务凭证（按调用者数据范围收窄；金额单位为元）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省不过滤"}, "category": {"enum": ["revenue", "expense"], "type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
385440582471913472	finance.report.dept_summary	部门财务汇总（生成财务报告的首选工具）：按部门汇总指定期间的收入、费用、利润与预算执行，金额单位为元，自动按调用者数据范围收窄。每个部门行只统计该部门自身，不含下级；需要本部门及下级时不要传 deptId。	{"type": "object", "properties": {"deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"}}}	{"type": "object", "properties": {"unit": {"type": "string"}, "total": {"type": "object"}, "period": {"type": "string"}, "departments": {"type": "array", "items": {"type": "object"}}}}	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
\.


--
-- Data for Name: sys_user; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_user (id, dept_id, user_name, password_hash, nickname, avatar, gender, email, tel, status, remark, create_time, update_time, create_by, update_by, deleted_at, post_id, token_version) FROM stdin;
234599166771462145	234599166771331073	admin	$argon2id$v=19$m=19456,t=2,p=1$Ghs30WMQ4ik86xKWX3oCQw$drgpQpW+bE0Pnml2ON4hRw8l8gVoeG90KKQ0Hkn7hII	超级管理员	383446625571442688	0	\N	\N	1	\N	2026-11-23 04:23:04.808066+00	2026-11-29 14:19:40.209958+00	234599166771462145	234599166771462145	\N	1	3
\.


--
-- Data for Name: sys_user_role; Type: TABLE DATA; Schema: public; Owner: -
--

COPY public.sys_user_role (user_id, role_id) FROM stdin;
234599166771462145	234599166771593217
\.


--
-- Name: _sqlx_migrations _sqlx_migrations_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public._sqlx_migrations
    ADD CONSTRAINT _sqlx_migrations_pkey PRIMARY KEY (version);


--
-- Name: fin_account fin_account_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_account
    ADD CONSTRAINT fin_account_code_key UNIQUE (code);


--
-- Name: fin_account fin_account_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_account
    ADD CONSTRAINT fin_account_pkey PRIMARY KEY (id);


--
-- Name: fin_budget fin_budget_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_budget
    ADD CONSTRAINT fin_budget_pkey PRIMARY KEY (id);


--
-- Name: fin_voucher fin_voucher_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_voucher
    ADD CONSTRAINT fin_voucher_pkey PRIMARY KEY (id);


--
-- Name: fin_voucher fin_voucher_voucher_no_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_voucher
    ADD CONSTRAINT fin_voucher_voucher_no_key UNIQUE (voucher_no);


--
-- Name: llm_conversation llm_conversation_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_conversation
    ADD CONSTRAINT llm_conversation_pkey PRIMARY KEY (id);


--
-- Name: llm_memory_embedding llm_memory_embedding_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_memory_embedding
    ADD CONSTRAINT llm_memory_embedding_pkey PRIMARY KEY (memory_id);


--
-- Name: llm_memory llm_memory_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_memory
    ADD CONSTRAINT llm_memory_pkey PRIMARY KEY (id);


--
-- Name: llm_message_attachment llm_message_attachment_message_id_file_id_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message_attachment
    ADD CONSTRAINT llm_message_attachment_message_id_file_id_key UNIQUE (message_id, file_id);


--
-- Name: llm_message_attachment llm_message_attachment_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message_attachment
    ADD CONSTRAINT llm_message_attachment_pkey PRIMARY KEY (id);


--
-- Name: llm_message llm_message_conversation_id_seq_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message
    ADD CONSTRAINT llm_message_conversation_id_seq_key UNIQUE (conversation_id, seq);


--
-- Name: llm_message llm_message_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message
    ADD CONSTRAINT llm_message_pkey PRIMARY KEY (id);


--
-- Name: llm_run llm_run_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_run
    ADD CONSTRAINT llm_run_pkey PRIMARY KEY (id);


--
-- Name: llm_run_step llm_run_step_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_run_step
    ADD CONSTRAINT llm_run_step_pkey PRIMARY KEY (id);


--
-- Name: llm_run_step llm_run_step_run_id_seq_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_run_step
    ADD CONSTRAINT llm_run_step_run_id_seq_key UNIQUE (run_id, seq);


--
-- Name: llm_usage_daily llm_usage_daily_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_usage_daily
    ADD CONSTRAINT llm_usage_daily_pkey PRIMARY KEY (user_id, day, model);


--
-- Name: kb_chunk pk_kb_chunk; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_chunk
    ADD CONSTRAINT pk_kb_chunk PRIMARY KEY (id);


--
-- Name: kb_document pk_kb_document; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_document
    ADD CONSTRAINT pk_kb_document PRIMARY KEY (id);


--
-- Name: kb_folder pk_kb_folder; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_folder
    ADD CONSTRAINT pk_kb_folder PRIMARY KEY (id);


--
-- Name: kb_ingest_job pk_kb_ingest_job; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_ingest_job
    ADD CONSTRAINT pk_kb_ingest_job PRIMARY KEY (id);


--
-- Name: kb_query_log pk_kb_query_log; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_query_log
    ADD CONSTRAINT pk_kb_query_log PRIMARY KEY (id);


--
-- Name: kb_space pk_kb_space; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space
    ADD CONSTRAINT pk_kb_space PRIMARY KEY (id);


--
-- Name: kb_space_grant pk_kb_space_grant; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space_grant
    ADD CONSTRAINT pk_kb_space_grant PRIMARY KEY (id);


--
-- Name: llm_agent pk_llm_agent; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent
    ADD CONSTRAINT pk_llm_agent PRIMARY KEY (id);


--
-- Name: llm_agent_version pk_llm_agent_version; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent_version
    ADD CONSTRAINT pk_llm_agent_version PRIMARY KEY (id);


--
-- Name: sys_config sys_config_config_key_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_config
    ADD CONSTRAINT sys_config_config_key_key UNIQUE (config_key);


--
-- Name: sys_config sys_config_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_config
    ADD CONSTRAINT sys_config_pkey PRIMARY KEY (id);


--
-- Name: sys_dept sys_dept_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dept
    ADD CONSTRAINT sys_dept_pkey PRIMARY KEY (id);


--
-- Name: sys_dict_item sys_dict_item_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dict_item
    ADD CONSTRAINT sys_dict_item_pkey PRIMARY KEY (id);


--
-- Name: sys_dict_item sys_dict_item_type_id_value_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dict_item
    ADD CONSTRAINT sys_dict_item_type_id_value_key UNIQUE (type_id, value);


--
-- Name: sys_dict_type sys_dict_type_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dict_type
    ADD CONSTRAINT sys_dict_type_code_key UNIQUE (code);


--
-- Name: sys_dict_type sys_dict_type_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dict_type
    ADD CONSTRAINT sys_dict_type_pkey PRIMARY KEY (id);


--
-- Name: sys_file sys_file_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_file
    ADD CONSTRAINT sys_file_pkey PRIMARY KEY (id);


--
-- Name: sys_login_log sys_login_log_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_login_log
    ADD CONSTRAINT sys_login_log_pkey PRIMARY KEY (id);


--
-- Name: sys_menu sys_menu_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_menu
    ADD CONSTRAINT sys_menu_pkey PRIMARY KEY (id);


--
-- Name: sys_oper_log sys_oper_log_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_oper_log
    ADD CONSTRAINT sys_oper_log_pkey PRIMARY KEY (id);


--
-- Name: sys_post sys_post_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_post
    ADD CONSTRAINT sys_post_name_key UNIQUE (name);


--
-- Name: sys_post sys_post_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_post
    ADD CONSTRAINT sys_post_pkey PRIMARY KEY (id);


--
-- Name: sys_prompt sys_prompt_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_prompt
    ADD CONSTRAINT sys_prompt_code_key UNIQUE (code);


--
-- Name: sys_prompt_eval sys_prompt_eval_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_prompt_eval
    ADD CONSTRAINT sys_prompt_eval_pkey PRIMARY KEY (id);


--
-- Name: sys_prompt_history sys_prompt_history_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_prompt_history
    ADD CONSTRAINT sys_prompt_history_pkey PRIMARY KEY (id);


--
-- Name: sys_prompt sys_prompt_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_prompt
    ADD CONSTRAINT sys_prompt_pkey PRIMARY KEY (id);


--
-- Name: sys_role sys_role_code_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role
    ADD CONSTRAINT sys_role_code_key UNIQUE (code);


--
-- Name: sys_role_dept sys_role_dept_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_dept
    ADD CONSTRAINT sys_role_dept_pkey PRIMARY KEY (role_id, dept_id);


--
-- Name: sys_role_menu sys_role_menu_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_menu
    ADD CONSTRAINT sys_role_menu_pkey PRIMARY KEY (role_id, menu_id);


--
-- Name: sys_role sys_role_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role
    ADD CONSTRAINT sys_role_pkey PRIMARY KEY (id);


--
-- Name: sys_role_tool sys_role_tool_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_tool
    ADD CONSTRAINT sys_role_tool_pkey PRIMARY KEY (role_id, tool_id);


--
-- Name: sys_storage sys_storage_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_storage
    ADD CONSTRAINT sys_storage_name_key UNIQUE (name);


--
-- Name: sys_storage sys_storage_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_storage
    ADD CONSTRAINT sys_storage_pkey PRIMARY KEY (id);


--
-- Name: sys_storage_setting sys_storage_setting_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_storage_setting
    ADD CONSTRAINT sys_storage_setting_pkey PRIMARY KEY (id);


--
-- Name: sys_tool sys_tool_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_tool
    ADD CONSTRAINT sys_tool_name_key UNIQUE (name);


--
-- Name: sys_tool sys_tool_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_tool
    ADD CONSTRAINT sys_tool_pkey PRIMARY KEY (id);


--
-- Name: sys_user sys_user_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user
    ADD CONSTRAINT sys_user_pkey PRIMARY KEY (id);


--
-- Name: sys_user_role sys_user_role_pkey; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user_role
    ADD CONSTRAINT sys_user_role_pkey PRIMARY KEY (user_id, role_id);


--
-- Name: sys_user sys_user_user_name_key; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user
    ADD CONSTRAINT sys_user_user_name_key UNIQUE (user_name);


--
-- Name: kb_chunk uq_kb_chunk_doc_seq; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_chunk
    ADD CONSTRAINT uq_kb_chunk_doc_seq UNIQUE (doc_id, seq);


--
-- Name: kb_space_grant uq_kb_space_grant_space_role; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space_grant
    ADD CONSTRAINT uq_kb_space_grant_space_role UNIQUE (space_id, role_id);


--
-- Name: llm_agent uq_llm_agent_code; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent
    ADD CONSTRAINT uq_llm_agent_code UNIQUE (code);


--
-- Name: llm_agent_version uq_llm_agent_version_no; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent_version
    ADD CONSTRAINT uq_llm_agent_version_no UNIQUE (agent_id, version_no);


--
-- Name: sys_prompt_history uq_prompt_history_version; Type: CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_prompt_history
    ADD CONSTRAINT uq_prompt_history_version UNIQUE (prompt_id, version_no);


--
-- Name: idx_config_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_config_status ON public.sys_config USING btree (status);


--
-- Name: idx_dict_item_type; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_dict_item_type ON public.sys_dict_item USING btree (type_id);


--
-- Name: idx_file_create_by; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_file_create_by ON public.sys_file USING btree (create_by);


--
-- Name: idx_file_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_file_dept ON public.sys_file USING btree (dept_id);


--
-- Name: idx_file_storage_hash; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_file_storage_hash ON public.sys_file USING btree (storage_id, content_hash);


--
-- Name: idx_fin_voucher_created_by; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_fin_voucher_created_by ON public.fin_voucher USING btree (created_by);


--
-- Name: idx_fin_voucher_period_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_fin_voucher_period_dept ON public.fin_voucher USING btree (period, dept_id);


--
-- Name: idx_kb_chunk_doc; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_chunk_doc ON public.kb_chunk USING btree (doc_id);


--
-- Name: idx_kb_chunk_embedding_hnsw; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_chunk_embedding_hnsw ON public.kb_chunk USING hnsw (embedding public.vector_cosine_ops) WHERE (embedding IS NOT NULL);


--
-- Name: idx_kb_chunk_space; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_chunk_space ON public.kb_chunk USING btree (space_id);


--
-- Name: idx_kb_document_space_folder; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_document_space_folder ON public.kb_document USING btree (space_id, folder_id);


--
-- Name: idx_kb_document_status; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_document_status ON public.kb_document USING btree (status);


--
-- Name: idx_kb_folder_space_parent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_folder_space_parent ON public.kb_folder USING btree (space_id, parent_id);


--
-- Name: idx_kb_ingest_job_claim; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_ingest_job_claim ON public.kb_ingest_job USING btree (status, next_run_at);


--
-- Name: idx_kb_ingest_job_doc; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_ingest_job_doc ON public.kb_ingest_job USING btree (doc_id);


--
-- Name: idx_kb_ingest_job_folder; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_ingest_job_folder ON public.kb_ingest_job USING btree (folder_id);


--
-- Name: idx_kb_query_log_spaces; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_query_log_spaces ON public.kb_query_log USING gin (space_ids);


--
-- Name: idx_kb_query_log_user_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_query_log_user_time ON public.kb_query_log USING btree (user_id, created_at);


--
-- Name: idx_kb_space_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_space_dept ON public.kb_space USING btree (dept_id);


--
-- Name: idx_kb_space_grant_role; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_space_grant_role ON public.kb_space_grant USING btree (role_id, space_id);


--
-- Name: idx_kb_space_owner; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_kb_space_owner ON public.kb_space USING btree (owner_id);


--
-- Name: idx_llm_agent_version_agent; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_agent_version_agent ON public.llm_agent_version USING btree (agent_id, version_no DESC);


--
-- Name: idx_llm_attachment_file; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_attachment_file ON public.llm_message_attachment USING btree (file_id);


--
-- Name: idx_llm_attachment_message; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_attachment_message ON public.llm_message_attachment USING btree (message_id, sort);


--
-- Name: idx_llm_conversation_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_conversation_user ON public.llm_conversation USING btree (user_id, last_message_at DESC);


--
-- Name: idx_llm_memory_embedding_hnsw; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_memory_embedding_hnsw ON public.llm_memory_embedding USING hnsw (embedding public.vector_cosine_ops);


--
-- Name: idx_llm_memory_expiry; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_memory_expiry ON public.llm_memory USING btree (expires_at) WHERE (((status)::text = 'active'::text) AND (expires_at IS NOT NULL));


--
-- Name: idx_llm_memory_scope; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_memory_scope ON public.llm_memory USING btree (scope_kind, scope_id, updated_at DESC);


--
-- Name: idx_llm_memory_source_ids; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_memory_source_ids ON public.llm_memory USING gin (source_ids);


--
-- Name: idx_llm_message_conversation; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_message_conversation ON public.llm_message USING btree (conversation_id, seq);


--
-- Name: idx_llm_run_claim; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_run_claim ON public.llm_run USING btree (status, run_after, id);


--
-- Name: idx_llm_run_step_kind_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_run_step_kind_created ON public.llm_run_step USING btree (kind, created_at);


--
-- Name: idx_llm_run_trace; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_run_trace ON public.llm_run USING btree (trace_id);


--
-- Name: idx_llm_run_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_run_user ON public.llm_run USING btree (user_id, created_at DESC);


--
-- Name: idx_llm_usage_daily_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_llm_usage_daily_dept ON public.llm_usage_daily USING btree (dept_id, day);


--
-- Name: idx_login_log_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_login_log_dept ON public.sys_login_log USING btree (dept_id, create_by);


--
-- Name: idx_login_log_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_login_log_time ON public.sys_login_log USING btree (login_time DESC);


--
-- Name: idx_menu_pid; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_menu_pid ON public.sys_menu USING btree (pid);


--
-- Name: idx_menu_tool; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_menu_tool ON public.sys_menu USING btree (tool_id);


--
-- Name: idx_oper_log_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_oper_log_dept ON public.sys_oper_log USING btree (dept_id, create_by);


--
-- Name: idx_oper_log_time; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_oper_log_time ON public.sys_oper_log USING btree (oper_time DESC);


--
-- Name: idx_prompt_eval_created; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_prompt_eval_created ON public.sys_prompt_eval USING btree (created_at DESC);


--
-- Name: idx_prompt_eval_prompt_version; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_prompt_eval_prompt_version ON public.sys_prompt_eval USING btree (prompt_id, version_no DESC);


--
-- Name: idx_prompt_history_prompt_version; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_prompt_history_prompt_version ON public.sys_prompt_history USING btree (prompt_id, version_no DESC);


--
-- Name: idx_role_menu_role; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_role_menu_role ON public.sys_role_menu USING btree (role_id);


--
-- Name: idx_role_tool_role; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_role_tool_role ON public.sys_role_tool USING btree (role_id);


--
-- Name: idx_user_create_by; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_create_by ON public.sys_user USING btree (create_by);


--
-- Name: idx_user_deleted; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_deleted ON public.sys_user USING btree (deleted_at);


--
-- Name: idx_user_dept; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_dept ON public.sys_user USING btree (dept_id);


--
-- Name: idx_user_post; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_post ON public.sys_user USING btree (post_id);


--
-- Name: idx_user_role_user; Type: INDEX; Schema: public; Owner: -
--

CREATE INDEX idx_user_role_user ON public.sys_user_role USING btree (user_id);


--
-- Name: uq_fin_budget_dept_period_category; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_fin_budget_dept_period_category ON public.fin_budget USING btree (dept_id, period, category);


--
-- Name: uq_kb_document_hash; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_kb_document_hash ON public.kb_document USING btree (space_id, content_hash) WHERE ((content_hash IS NOT NULL) AND (deleted_at IS NULL));


--
-- Name: uq_kb_folder_name; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_kb_folder_name ON public.kb_folder USING btree (space_id, COALESCE(parent_id, (0)::bigint), name) WHERE (deleted_at IS NULL);


--
-- Name: uq_kb_ingest_job_active_doc; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_kb_ingest_job_active_doc ON public.kb_ingest_job USING btree (doc_id, job_type) WHERE ((status = ANY (ARRAY[0, 1])) AND (doc_id IS NOT NULL));


--
-- Name: uq_kb_ingest_job_active_folder; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_kb_ingest_job_active_folder ON public.kb_ingest_job USING btree (folder_id, job_type) WHERE ((status = ANY (ARRAY[0, 1])) AND (folder_id IS NOT NULL));


--
-- Name: uq_kb_space_name; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_kb_space_name ON public.kb_space USING btree (space_type, COALESCE(owner_id, (0)::bigint), COALESCE(dept_id, (0)::bigint), name) WHERE (deleted_at IS NULL);


--
-- Name: uq_llm_memory_active_dedupe; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_llm_memory_active_dedupe ON public.llm_memory USING btree (scope_kind, scope_id, kind, dedupe_key) WHERE (((status)::text = 'active'::text) AND (dedupe_key IS NOT NULL));


--
-- Name: uq_sys_menu_tool_id; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_sys_menu_tool_id ON public.sys_menu USING btree (tool_id) WHERE (tool_id IS NOT NULL);


--
-- Name: uq_sys_prompt_default; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_sys_prompt_default ON public.sys_prompt USING btree (is_default) WHERE (is_default AND (status = 1));


--
-- Name: uq_sys_prompt_post; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX uq_sys_prompt_post ON public.sys_prompt USING btree (post_id) WHERE ((post_id IS NOT NULL) AND (status = 1));


--
-- Name: ux_file_uploader_hash; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_file_uploader_hash ON public.sys_file USING btree (create_by, content_hash);


--
-- Name: ux_llm_memory_source_message; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_llm_memory_source_message ON public.llm_memory USING btree (source_message_id) WHERE ((source_message_id IS NOT NULL) AND ((status)::text <> 'deleted'::text));


--
-- Name: INDEX ux_llm_memory_source_message; Type: COMMENT; Schema: public; Owner: -
--

COMMENT ON INDEX public.ux_llm_memory_source_message IS '同一来源消息仅允许一条未删除的长期记忆；软删后可重建，由仓储冲突处理保证幂等返回';


--
-- Name: ux_storage_default; Type: INDEX; Schema: public; Owner: -
--

CREATE UNIQUE INDEX ux_storage_default ON public.sys_storage USING btree (is_default) WHERE is_default;


--
-- Name: fin_budget fin_budget_dept_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_budget
    ADD CONSTRAINT fin_budget_dept_id_fkey FOREIGN KEY (dept_id) REFERENCES public.sys_dept(id);


--
-- Name: fin_voucher fin_voucher_account_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_voucher
    ADD CONSTRAINT fin_voucher_account_id_fkey FOREIGN KEY (account_id) REFERENCES public.fin_account(id);


--
-- Name: fin_voucher fin_voucher_dept_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.fin_voucher
    ADD CONSTRAINT fin_voucher_dept_id_fkey FOREIGN KEY (dept_id) REFERENCES public.sys_dept(id);


--
-- Name: kb_chunk kb_chunk_doc_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_chunk
    ADD CONSTRAINT kb_chunk_doc_id_fkey FOREIGN KEY (doc_id) REFERENCES public.kb_document(id);


--
-- Name: kb_chunk kb_chunk_space_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_chunk
    ADD CONSTRAINT kb_chunk_space_id_fkey FOREIGN KEY (space_id) REFERENCES public.kb_space(id);


--
-- Name: kb_document kb_document_file_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_document
    ADD CONSTRAINT kb_document_file_id_fkey FOREIGN KEY (file_id) REFERENCES public.sys_file(id);


--
-- Name: kb_document kb_document_folder_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_document
    ADD CONSTRAINT kb_document_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES public.kb_folder(id);


--
-- Name: kb_document kb_document_space_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_document
    ADD CONSTRAINT kb_document_space_id_fkey FOREIGN KEY (space_id) REFERENCES public.kb_space(id);


--
-- Name: kb_folder kb_folder_parent_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_folder
    ADD CONSTRAINT kb_folder_parent_id_fkey FOREIGN KEY (parent_id) REFERENCES public.kb_folder(id);


--
-- Name: kb_folder kb_folder_space_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_folder
    ADD CONSTRAINT kb_folder_space_id_fkey FOREIGN KEY (space_id) REFERENCES public.kb_space(id);


--
-- Name: kb_ingest_job kb_ingest_job_doc_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_ingest_job
    ADD CONSTRAINT kb_ingest_job_doc_id_fkey FOREIGN KEY (doc_id) REFERENCES public.kb_document(id);


--
-- Name: kb_ingest_job kb_ingest_job_folder_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_ingest_job
    ADD CONSTRAINT kb_ingest_job_folder_id_fkey FOREIGN KEY (folder_id) REFERENCES public.kb_folder(id);


--
-- Name: kb_query_log kb_query_log_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_query_log
    ADD CONSTRAINT kb_query_log_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.sys_user(id);


--
-- Name: kb_space kb_space_dept_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space
    ADD CONSTRAINT kb_space_dept_id_fkey FOREIGN KEY (dept_id) REFERENCES public.sys_dept(id);


--
-- Name: kb_space_grant kb_space_grant_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space_grant
    ADD CONSTRAINT kb_space_grant_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.sys_role(id);


--
-- Name: kb_space_grant kb_space_grant_space_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space_grant
    ADD CONSTRAINT kb_space_grant_space_id_fkey FOREIGN KEY (space_id) REFERENCES public.kb_space(id);


--
-- Name: kb_space kb_space_owner_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.kb_space
    ADD CONSTRAINT kb_space_owner_id_fkey FOREIGN KEY (owner_id) REFERENCES public.sys_user(id);


--
-- Name: llm_agent_version llm_agent_version_agent_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent_version
    ADD CONSTRAINT llm_agent_version_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES public.llm_agent(id);


--
-- Name: llm_agent_version llm_agent_version_prompt_version_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_agent_version
    ADD CONSTRAINT llm_agent_version_prompt_version_id_fkey FOREIGN KEY (prompt_version_id) REFERENCES public.sys_prompt_history(id);


--
-- Name: llm_memory_embedding llm_memory_embedding_memory_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_memory_embedding
    ADD CONSTRAINT llm_memory_embedding_memory_id_fkey FOREIGN KEY (memory_id) REFERENCES public.llm_memory(id) ON DELETE CASCADE;


--
-- Name: llm_message_attachment llm_message_attachment_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message_attachment
    ADD CONSTRAINT llm_message_attachment_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.llm_conversation(id) ON DELETE CASCADE;


--
-- Name: llm_message_attachment llm_message_attachment_message_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message_attachment
    ADD CONSTRAINT llm_message_attachment_message_id_fkey FOREIGN KEY (message_id) REFERENCES public.llm_message(id) ON DELETE CASCADE;


--
-- Name: llm_message llm_message_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_message
    ADD CONSTRAINT llm_message_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.llm_conversation(id) ON DELETE CASCADE;


--
-- Name: llm_run llm_run_conversation_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_run
    ADD CONSTRAINT llm_run_conversation_id_fkey FOREIGN KEY (conversation_id) REFERENCES public.llm_conversation(id) ON DELETE CASCADE;


--
-- Name: llm_run_step llm_run_step_run_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.llm_run_step
    ADD CONSTRAINT llm_run_step_run_id_fkey FOREIGN KEY (run_id) REFERENCES public.llm_run(id) ON DELETE CASCADE;


--
-- Name: sys_dept sys_dept_pid_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dept
    ADD CONSTRAINT sys_dept_pid_fkey FOREIGN KEY (pid) REFERENCES public.sys_dept(id);


--
-- Name: sys_dict_item sys_dict_item_type_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_dict_item
    ADD CONSTRAINT sys_dict_item_type_id_fkey FOREIGN KEY (type_id) REFERENCES public.sys_dict_type(id) ON DELETE CASCADE;


--
-- Name: sys_file sys_file_storage_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_file
    ADD CONSTRAINT sys_file_storage_id_fkey FOREIGN KEY (storage_id) REFERENCES public.sys_storage(id);


--
-- Name: sys_menu sys_menu_pid_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_menu
    ADD CONSTRAINT sys_menu_pid_fkey FOREIGN KEY (pid) REFERENCES public.sys_menu(id);


--
-- Name: sys_menu sys_menu_tool_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_menu
    ADD CONSTRAINT sys_menu_tool_id_fkey FOREIGN KEY (tool_id) REFERENCES public.sys_tool(id) ON DELETE RESTRICT;


--
-- Name: sys_role_dept sys_role_dept_dept_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_dept
    ADD CONSTRAINT sys_role_dept_dept_id_fkey FOREIGN KEY (dept_id) REFERENCES public.sys_dept(id) ON DELETE CASCADE;


--
-- Name: sys_role_dept sys_role_dept_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_dept
    ADD CONSTRAINT sys_role_dept_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.sys_role(id) ON DELETE CASCADE;


--
-- Name: sys_role_menu sys_role_menu_menu_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_menu
    ADD CONSTRAINT sys_role_menu_menu_id_fkey FOREIGN KEY (menu_id) REFERENCES public.sys_menu(id) ON DELETE CASCADE;


--
-- Name: sys_role_menu sys_role_menu_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_menu
    ADD CONSTRAINT sys_role_menu_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.sys_role(id) ON DELETE CASCADE;


--
-- Name: sys_role_tool sys_role_tool_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_tool
    ADD CONSTRAINT sys_role_tool_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.sys_role(id) ON DELETE CASCADE;


--
-- Name: sys_role_tool sys_role_tool_tool_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_role_tool
    ADD CONSTRAINT sys_role_tool_tool_id_fkey FOREIGN KEY (tool_id) REFERENCES public.sys_tool(id) ON DELETE CASCADE;


--
-- Name: sys_user sys_user_dept_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user
    ADD CONSTRAINT sys_user_dept_id_fkey FOREIGN KEY (dept_id) REFERENCES public.sys_dept(id);


--
-- Name: sys_user sys_user_post_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user
    ADD CONSTRAINT sys_user_post_id_fkey FOREIGN KEY (post_id) REFERENCES public.sys_post(id);


--
-- Name: sys_user_role sys_user_role_role_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user_role
    ADD CONSTRAINT sys_user_role_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.sys_role(id) ON DELETE CASCADE;


--
-- Name: sys_user_role sys_user_role_user_id_fkey; Type: FK CONSTRAINT; Schema: public; Owner: -
--

ALTER TABLE ONLY public.sys_user_role
    ADD CONSTRAINT sys_user_role_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.sys_user(id) ON DELETE CASCADE;


--
-- PostgreSQL database dump complete
--

\unrestrict SzapjijeHw6LArji2NUNZgjCNwCdEihhw2xaVZt02edWbDya0Mcn9HfwlyjpPxQ

-- ============================================================
-- 模块增量建表与可配置项种子（幂等），随初始化脚本一并人工导入
-- 说明：空库由上方快照建表并写入基础数据，本段兜底补齐模块表与配置项；
--       重复导入不会覆盖人工修改，也不会写入任何角色授权。
-- ============================================================

SET search_path TO public;

-- 知识库模块（L0）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_init.sql 初始化建表。
-- 约定：bigint 主键由应用层雪花 id 生成；时间使用 timestamptz；软删使用 deleted_at。

CREATE TABLE IF NOT EXISTS public.kb_space (
    id bigint NOT NULL,
    name character varying(128) NOT NULL,
    description text,
    space_type smallint NOT NULL,
    owner_id bigint NOT NULL REFERENCES public.sys_user(id),
    dept_id bigint REFERENCES public.sys_dept(id),
    status smallint DEFAULT 1 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_space PRIMARY KEY (id),
    CONSTRAINT ck_kb_space_type CHECK (space_type IN (1, 2, 3)),
    CONSTRAINT ck_kb_space_status CHECK (status IN (1, 2))
);

COMMENT ON TABLE public.kb_space IS '知识库空间：个人 / 部门 / 公司三级资源容器';
COMMENT ON COLUMN public.kb_space.id IS '空间主键（雪花 id）';
COMMENT ON COLUMN public.kb_space.name IS '空间名称';
COMMENT ON COLUMN public.kb_space.description IS '空间描述';
COMMENT ON COLUMN public.kb_space.space_type IS '空间类型：1=个人，2=部门，3=公司';
COMMENT ON COLUMN public.kb_space.owner_id IS '空间 owner，拥有全部等级';
COMMENT ON COLUMN public.kb_space.dept_id IS '部门空间归属部门；个人/公司为空';
COMMENT ON COLUMN public.kb_space.status IS '状态：1=启用，2=归档';
COMMENT ON COLUMN public.kb_space.created_by IS '创建人';
COMMENT ON COLUMN public.kb_space.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_space.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_space.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_space.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_space_name
    ON public.kb_space (space_type, COALESCE(owner_id, 0), COALESCE(dept_id, 0), name)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_space_owner ON public.kb_space (owner_id);
CREATE INDEX IF NOT EXISTS idx_kb_space_dept ON public.kb_space (dept_id);

CREATE TABLE IF NOT EXISTS public.kb_space_grant (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    role_id bigint NOT NULL REFERENCES public.sys_role(id),
    grant_level smallint NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_space_grant PRIMARY KEY (id),
    CONSTRAINT uq_kb_space_grant_space_role UNIQUE (space_id, role_id),
    CONSTRAINT ck_kb_space_grant_level CHECK (grant_level IN (1, 2, 3, 4))
);

COMMENT ON TABLE public.kb_space_grant IS '空间额外授权：角色 × 空间 × 等级；基线可见性不落此表';
COMMENT ON COLUMN public.kb_space_grant.id IS '授权主键（雪花 id）';
COMMENT ON COLUMN public.kb_space_grant.space_id IS '知识库空间 id';
COMMENT ON COLUMN public.kb_space_grant.role_id IS '角色 id，授权以角色为唯一来源';
COMMENT ON COLUMN public.kb_space_grant.grant_level IS '等级：1=读，2=问，3=写，4=管理';
COMMENT ON COLUMN public.kb_space_grant.created_by IS '创建人';
COMMENT ON COLUMN public.kb_space_grant.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_space_grant.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_space_grant.updated_at IS '更新时间';

CREATE INDEX IF NOT EXISTS idx_kb_space_grant_role
    ON public.kb_space_grant (role_id, space_id);

CREATE TABLE IF NOT EXISTS public.kb_folder (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    parent_id bigint REFERENCES public.kb_folder(id),
    name character varying(128) NOT NULL,
    ancestors text DEFAULT '' NOT NULL,
    summary text,
    summary_status smallint DEFAULT 0 NOT NULL,
    summary_version integer DEFAULT 0 NOT NULL,
    summary_source smallint DEFAULT 0 NOT NULL,
    summary_prompt_version character varying(64),
    summary_compiled_at timestamp with time zone,
    doc_count integer DEFAULT 0 NOT NULL,
    sort integer DEFAULT 0 NOT NULL,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_folder PRIMARY KEY (id),
    CONSTRAINT ck_kb_folder_summary_status CHECK (summary_status IN (0, 1, 2, 3)),
    CONSTRAINT ck_kb_folder_summary_source CHECK (summary_source IN (0, 1, 2))
);

-- 存量库增量补齐：概要来源与编译信息
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_source smallint DEFAULT 0 NOT NULL;
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_prompt_version character varying(64);
ALTER TABLE public.kb_folder ADD COLUMN IF NOT EXISTS summary_compiled_at timestamp with time zone;

COMMENT ON TABLE public.kb_folder IS '知识库目录：空间内树形组织，承载 llm_wiki 概要';
COMMENT ON COLUMN public.kb_folder.id IS '目录主键（雪花 id）';
COMMENT ON COLUMN public.kb_folder.space_id IS '所属空间 id';
COMMENT ON COLUMN public.kb_folder.parent_id IS '父目录 id；根目录为空';
COMMENT ON COLUMN public.kb_folder.name IS '目录名称';
COMMENT ON COLUMN public.kb_folder.ancestors IS '祖先路径，形如 /1/2/';
COMMENT ON COLUMN public.kb_folder.summary IS '目录概要正文';
COMMENT ON COLUMN public.kb_folder.summary_status IS '概要状态：0=无，1=编译中，2=已编译，3=失败';
COMMENT ON COLUMN public.kb_folder.summary_version IS '概要版本号，编译成功后递增';
COMMENT ON COLUMN public.kb_folder.summary_source IS '概要来源：0=无，1=AI 编译，2=人工编辑';
COMMENT ON COLUMN public.kb_folder.summary_prompt_version IS '编译所用提示词版本；人工编辑为空';
COMMENT ON COLUMN public.kb_folder.summary_compiled_at IS '最近一次编译 / 人工编辑时间';
COMMENT ON COLUMN public.kb_folder.doc_count IS '目录内文档数缓存';
COMMENT ON COLUMN public.kb_folder.sort IS '同级排序值';
COMMENT ON COLUMN public.kb_folder.created_by IS '创建人';
COMMENT ON COLUMN public.kb_folder.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_folder.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_folder.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_folder.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_folder_name
    ON public.kb_folder (space_id, COALESCE(parent_id, 0), name)
    WHERE deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_folder_space_parent
    ON public.kb_folder (space_id, parent_id);

CREATE TABLE IF NOT EXISTS public.kb_document (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    folder_id bigint NOT NULL REFERENCES public.kb_folder(id),
    title character varying(256) NOT NULL,
    doc_type character varying(32) NOT NULL,
    file_id bigint REFERENCES public.sys_file(id),
    source_type character varying(32) DEFAULT 'upload' NOT NULL,
    external_id character varying(256),
    source_url text,
    sync_cursor text,
    source_meta jsonb,
    content_hash character varying(64),
    status smallint DEFAULT 0 NOT NULL,
    chunk_count integer DEFAULT 0 NOT NULL,
    error_msg text,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    deleted_at timestamp with time zone,
    CONSTRAINT pk_kb_document PRIMARY KEY (id),
    CONSTRAINT ck_kb_document_status CHECK (status IN (0, 1, 2, 3, 4))
);

COMMENT ON TABLE public.kb_document IS '知识库文档：引用 sys_file 或外部来源，不复制文件正文';
COMMENT ON COLUMN public.kb_document.id IS '文档主键（雪花 id）';
COMMENT ON COLUMN public.kb_document.space_id IS '所属空间 id';
COMMENT ON COLUMN public.kb_document.folder_id IS '所属目录 id';
COMMENT ON COLUMN public.kb_document.title IS '文档标题';
COMMENT ON COLUMN public.kb_document.doc_type IS '文档类型：markdown/text/pdf/docx/xlsx/html/image 等';
COMMENT ON COLUMN public.kb_document.file_id IS 'sys_file id；外部来源可为空';
COMMENT ON COLUMN public.kb_document.source_type IS '来源类型：upload/connector/url 等';
COMMENT ON COLUMN public.kb_document.external_id IS '外部来源唯一 id，做增量同步幂等';
COMMENT ON COLUMN public.kb_document.source_url IS '外部来源地址';
COMMENT ON COLUMN public.kb_document.sync_cursor IS '连接器同步游标';
COMMENT ON COLUMN public.kb_document.source_meta IS '来源扩展元数据';
COMMENT ON COLUMN public.kb_document.content_hash IS '内容哈希，用于同空间去重';
COMMENT ON COLUMN public.kb_document.status IS '状态：0=草稿，1=解析中，2=已索引，3=失败，4=归档';
COMMENT ON COLUMN public.kb_document.chunk_count IS '切片数缓存';
COMMENT ON COLUMN public.kb_document.error_msg IS '最近一次失败原因';
COMMENT ON COLUMN public.kb_document.created_by IS '创建人';
COMMENT ON COLUMN public.kb_document.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_document.updated_by IS '更新人';
COMMENT ON COLUMN public.kb_document.updated_at IS '更新时间';
COMMENT ON COLUMN public.kb_document.deleted_at IS '软删时间；空表示未删除';

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_document_hash
    ON public.kb_document (space_id, content_hash)
    WHERE content_hash IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX IF NOT EXISTS idx_kb_document_space_folder
    ON public.kb_document (space_id, folder_id);

CREATE INDEX IF NOT EXISTS idx_kb_document_status
    ON public.kb_document (status);

CREATE TABLE IF NOT EXISTS public.kb_chunk (
    id bigint NOT NULL,
    space_id bigint NOT NULL REFERENCES public.kb_space(id),
    doc_id bigint NOT NULL REFERENCES public.kb_document(id),
    seq integer NOT NULL,
    content text NOT NULL,
    token_count integer DEFAULT 0 NOT NULL,
    modality character varying(16) DEFAULT 'text' NOT NULL,
    asset_id bigint,
    page_no integer,
    bbox jsonb,
    ocr_confidence real,
    meta jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_chunk PRIMARY KEY (id),
    CONSTRAINT uq_kb_chunk_doc_seq UNIQUE (doc_id, seq)
);

-- L6：向量检索列；写入与查询必须同一模型同一维度
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding vector(1024);
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding_model character varying(128);
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedding_dimension integer;
ALTER TABLE public.kb_chunk ADD COLUMN IF NOT EXISTS embedded_at timestamp with time zone;

COMMENT ON TABLE public.kb_chunk IS '知识库切片：检索单位；L6 起按同一模型写入向量，关键词检索保持可用';
COMMENT ON COLUMN public.kb_chunk.id IS '切片主键（雪花 id）';
COMMENT ON COLUMN public.kb_chunk.space_id IS '所属空间 id，冗余用于权限过滤';
COMMENT ON COLUMN public.kb_chunk.doc_id IS '所属文档 id';
COMMENT ON COLUMN public.kb_chunk.seq IS '文档内切片序号';
COMMENT ON COLUMN public.kb_chunk.content IS '切片正文';
COMMENT ON COLUMN public.kb_chunk.token_count IS '估算 token 数';
COMMENT ON COLUMN public.kb_chunk.modality IS '模态：text/ocr/caption/image，默认 text';
COMMENT ON COLUMN public.kb_chunk.asset_id IS '视觉资产 id，预留字段';
COMMENT ON COLUMN public.kb_chunk.page_no IS '页码，预留视觉/PDF 引用';
COMMENT ON COLUMN public.kb_chunk.bbox IS '区域坐标，预留视觉引用';
COMMENT ON COLUMN public.kb_chunk.ocr_confidence IS 'OCR 置信度，预留';
COMMENT ON COLUMN public.kb_chunk.meta IS '切片扩展元数据';
COMMENT ON COLUMN public.kb_chunk.embedding IS '文本嵌入，pgvector 余弦距离；未启用嵌入时为空';
COMMENT ON COLUMN public.kb_chunk.embedding_model IS '嵌入模型标识；不同模型不互相召回';
COMMENT ON COLUMN public.kb_chunk.embedding_dimension IS '向量维度，必须与列定义一致';
COMMENT ON COLUMN public.kb_chunk.embedded_at IS '最近一次写入向量的时间';
COMMENT ON COLUMN public.kb_chunk.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_kb_chunk_space ON public.kb_chunk (space_id);
CREATE INDEX IF NOT EXISTS idx_kb_chunk_doc ON public.kb_chunk (doc_id);

CREATE INDEX IF NOT EXISTS idx_kb_chunk_embedding_hnsw
    ON public.kb_chunk USING hnsw (embedding vector_cosine_ops)
    WHERE embedding IS NOT NULL;

CREATE TABLE IF NOT EXISTS public.kb_ingest_job (
    id bigint NOT NULL,
    doc_id bigint REFERENCES public.kb_document(id),
    folder_id bigint REFERENCES public.kb_folder(id),
    job_type character varying(16) DEFAULT 'ingest' NOT NULL,
    stage character varying(32),
    status smallint DEFAULT 0 NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    max_attempts integer DEFAULT 3 NOT NULL,
    next_run_at timestamp with time zone DEFAULT now() NOT NULL,
    lease_until timestamp with time zone,
    last_error text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_ingest_job PRIMARY KEY (id),
    CONSTRAINT ck_kb_ingest_job_status CHECK (status IN (0, 1, 2, 3, 4))
);

-- 存量库增量补齐：编译任务以目录为单位，doc_id 允许为空
ALTER TABLE public.kb_ingest_job ALTER COLUMN doc_id DROP NOT NULL;
ALTER TABLE public.kb_ingest_job ADD COLUMN IF NOT EXISTS folder_id bigint REFERENCES public.kb_folder(id);

COMMENT ON TABLE public.kb_ingest_job IS '知识库异步任务：摄取 / 编译 / 重建，支持租约与重试';
COMMENT ON COLUMN public.kb_ingest_job.id IS '任务主键（雪花 id）';
COMMENT ON COLUMN public.kb_ingest_job.doc_id IS '关联文档 id；编译任务为空';
COMMENT ON COLUMN public.kb_ingest_job.folder_id IS '关联目录 id；编译任务使用';
COMMENT ON COLUMN public.kb_ingest_job.job_type IS '任务类型：ingest/compile/reindex';
COMMENT ON COLUMN public.kb_ingest_job.stage IS '当前阶段：queued/parse/chunk/index/compile 等';
COMMENT ON COLUMN public.kb_ingest_job.status IS '状态：0=排队，1=运行，2=成功，3=失败，4=死信';
COMMENT ON COLUMN public.kb_ingest_job.attempt IS '已尝试次数';
COMMENT ON COLUMN public.kb_ingest_job.max_attempts IS '最大尝试次数';
COMMENT ON COLUMN public.kb_ingest_job.next_run_at IS '下次可执行时间';
COMMENT ON COLUMN public.kb_ingest_job.lease_until IS '租约到期时间，防并发领取';
COMMENT ON COLUMN public.kb_ingest_job.last_error IS '最近一次错误';
COMMENT ON COLUMN public.kb_ingest_job.created_at IS '创建时间';
COMMENT ON COLUMN public.kb_ingest_job.updated_at IS '更新时间';

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_claim
    ON public.kb_ingest_job (status, next_run_at);

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_doc
    ON public.kb_ingest_job (doc_id);

CREATE INDEX IF NOT EXISTS idx_kb_ingest_job_folder
    ON public.kb_ingest_job (folder_id);

-- 同一文档 / 目录同一类型最多一个在途任务，重复入队由唯一索引兜底
CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_ingest_job_active_doc
    ON public.kb_ingest_job (doc_id, job_type)
    WHERE status IN (0, 1) AND doc_id IS NOT NULL;

CREATE UNIQUE INDEX IF NOT EXISTS uq_kb_ingest_job_active_folder
    ON public.kb_ingest_job (folder_id, job_type)
    WHERE status IN (0, 1) AND folder_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS public.kb_query_log (
    id bigint NOT NULL,
    user_id bigint NOT NULL REFERENCES public.sys_user(id),
    space_ids bigint[] DEFAULT '{}' NOT NULL,
    query text NOT NULL,
    hits integer DEFAULT 0 NOT NULL,
    latency_ms integer DEFAULT 0 NOT NULL,
    run_id bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_kb_query_log PRIMARY KEY (id)
);

COMMENT ON TABLE public.kb_query_log IS '知识库检索日志：用于审计、调优与评测';
COMMENT ON COLUMN public.kb_query_log.id IS '日志主键（雪花 id）';
COMMENT ON COLUMN public.kb_query_log.user_id IS '检索用户 id';
COMMENT ON COLUMN public.kb_query_log.space_ids IS '本次检索覆盖的空间 id 集合';
COMMENT ON COLUMN public.kb_query_log.query IS '查询文本';
COMMENT ON COLUMN public.kb_query_log.hits IS '命中数';
COMMENT ON COLUMN public.kb_query_log.latency_ms IS '耗时毫秒';
COMMENT ON COLUMN public.kb_query_log.run_id IS '关联 LLM run id，可为空';
COMMENT ON COLUMN public.kb_query_log.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_kb_query_log_user_time
    ON public.kb_query_log (user_id, created_at);

CREATE INDEX IF NOT EXISTS idx_kb_query_log_spaces
    ON public.kb_query_log USING GIN (space_ids);

-- LLM Agent 版本化（L4）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_init.sql 初始化建表。
-- 约定：bigint 主键由应用层雪花 id 生成；提示词只引用 sys_prompt_history.id，不复制正文。

CREATE TABLE IF NOT EXISTS public.llm_agent (
    id bigint NOT NULL,
    code character varying(64) NOT NULL,
    name character varying(128) NOT NULL,
    description character varying(512),
    status smallint DEFAULT 0 NOT NULL,
    current_version_id bigint,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_by bigint,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_code UNIQUE (code),
    CONSTRAINT ck_llm_agent_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent IS 'LLM Agent：稳定身份与当前发布版本指针';
COMMENT ON COLUMN public.llm_agent.id IS 'Agent 主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent.code IS '稳定编码，创建后不可修改';
COMMENT ON COLUMN public.llm_agent.name IS '展示名称';
COMMENT ON COLUMN public.llm_agent.description IS '描述';
COMMENT ON COLUMN public.llm_agent.status IS '状态：0=草稿，1=已发布，2=已停用';
COMMENT ON COLUMN public.llm_agent.current_version_id IS '当前发布版本 id；只指向已发布版本';
COMMENT ON COLUMN public.llm_agent.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent.created_at IS '创建时间';
COMMENT ON COLUMN public.llm_agent.updated_by IS '更新人';
COMMENT ON COLUMN public.llm_agent.updated_at IS '更新时间';

CREATE TABLE IF NOT EXISTS public.llm_agent_version (
    id bigint NOT NULL,
    agent_id bigint NOT NULL REFERENCES public.llm_agent(id),
    version_no integer NOT NULL,
    prompt_version_id bigint NOT NULL REFERENCES public.sys_prompt_history(id),
    tool_whitelist jsonb,
    kb_space_ids bigint[],
    model_config jsonb DEFAULT '{}'::jsonb NOT NULL,
    status smallint DEFAULT 0 NOT NULL,
    published_by bigint,
    published_at timestamp with time zone,
    created_by bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_agent_version PRIMARY KEY (id),
    CONSTRAINT uq_llm_agent_version_no UNIQUE (agent_id, version_no),
    CONSTRAINT ck_llm_agent_version_status CHECK (status IN (0, 1, 2))
);

COMMENT ON TABLE public.llm_agent_version IS 'Agent 版本：提示词引用、工具白名单、知识空间与模型参数';
COMMENT ON COLUMN public.llm_agent_version.id IS '版本主键（雪花 id）';
COMMENT ON COLUMN public.llm_agent_version.agent_id IS '所属 Agent';
COMMENT ON COLUMN public.llm_agent_version.version_no IS 'Agent 内版本号，从 1 递增';
COMMENT ON COLUMN public.llm_agent_version.prompt_version_id IS 'sys_prompt_history.id；不复制提示词正文';
COMMENT ON COLUMN public.llm_agent_version.tool_whitelist IS '工具白名单：null=不限制，[]=无工具';
COMMENT ON COLUMN public.llm_agent_version.kb_space_ids IS '知识空间范围：null/空=不额外收窄';
COMMENT ON COLUMN public.llm_agent_version.model_config IS '模型参数：model/temperature/maxTokens';
COMMENT ON COLUMN public.llm_agent_version.status IS '状态：0=草稿，1=已发布，2=归档';
COMMENT ON COLUMN public.llm_agent_version.published_by IS '发布人';
COMMENT ON COLUMN public.llm_agent_version.published_at IS '发布时间';
COMMENT ON COLUMN public.llm_agent_version.created_by IS '创建人';
COMMENT ON COLUMN public.llm_agent_version.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_llm_agent_version_agent
    ON public.llm_agent_version (agent_id, version_no DESC);

-- run 固定 Agent 与版本；旧 run 两列为空，仍按原 prompt_version_id 回放
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_id bigint;
ALTER TABLE public.llm_run ADD COLUMN IF NOT EXISTS agent_version_id bigint;
ALTER TABLE public.llm_conversation ADD COLUMN IF NOT EXISTS agent_id bigint;

-- 财务模块表结构（幂等增量脚本，人工导入）
-- 适用：存量库 / 测试库增量执行；空库由 lingomesh_init.sql 初始化建表。

CREATE TABLE IF NOT EXISTS public.fin_account (
id bigint PRIMARY KEY,
code text NOT NULL UNIQUE,
name text NOT NULL,
category text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
status smallint NOT NULL DEFAULT 1,
created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS public.fin_voucher (
id bigint PRIMARY KEY,
voucher_no text NOT NULL UNIQUE,
dept_id bigint NOT NULL REFERENCES public.sys_dept (id),
period text NOT NULL,
voucher_date date NOT NULL,
account_id bigint NOT NULL REFERENCES public.fin_account (id),
summary text NOT NULL,
debit_cents bigint NOT NULL DEFAULT 0,
credit_cents bigint NOT NULL DEFAULT 0,
created_by bigint NOT NULL,
created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_fin_voucher_period_dept
ON public.fin_voucher (period, dept_id);
CREATE INDEX IF NOT EXISTS idx_fin_voucher_created_by
ON public.fin_voucher (created_by);
CREATE TABLE IF NOT EXISTS public.fin_budget (
id bigint PRIMARY KEY,
dept_id bigint NOT NULL REFERENCES public.sys_dept (id),
period text NOT NULL,
category text NOT NULL CHECK (category = ANY (ARRAY['revenue'::text, 'expense'::text])),
amount_cents bigint NOT NULL DEFAULT 0,
created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_fin_budget_dept_period_category
ON public.fin_budget (dept_id, period, category);

\set ON_ERROR_STOP on
SET search_path TO public;

-- 1. 工具注册表：以代码 tool_catalog 为准，按 name 去重；代码目录外的 macro 工具会被停用
DROP TABLE IF EXISTS seed_sys_tool;
CREATE TEMP TABLE seed_sys_tool (LIKE public.sys_tool);
COPY seed_sys_tool (id, name, description, input_schema, output_schema, exposure, route, source, version, status, created_at, updated_at, super_only) FROM stdin;
234599166771724310	tool.list	按功能模块分组分页查询工具清单（按名称 / 暴露面 / 状态筛选）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": ["registered", "disabled"], "type": "string"}, "keyword": {"type": "string"}, "exposure": {"enum": ["llm", "api", "both"], "type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724312	tool.delete	删除已停用且无按钮引用的工具	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724313	tool.test	在线调用测试指定工具	{"type": "object", "required": ["name"], "properties": {"name": {"type": "string"}, "params": {"type": "object"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
384743800813260800	file.read	读取文本文件内容（offset 与 limit 为字符数，默认 4000、上限 12000；返回 nextOffset 供续读；非文本或超过 8MB 拒绝）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "limit": {"type": "integer", "maximum": 12000, "minimum": 1}, "offset": {"type": "integer", "minimum": 0}}}	{"type": "object", "properties": {"id": {"type": "string"}, "mime": {"type": ["string", "null"]}, "name": {"type": "string"}, "size": {"type": "integer"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}, "content": {"type": "string"}, "encoding": {"type": "string"}, "truncated": {"type": "boolean"}, "nextOffset": {"type": ["integer", "null"]}, "totalChars": {"type": "integer"}}}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
383250061066375177	storage.update	编辑存储连接（secretKey 留空表示保持原值）	{"type": "object", "required": ["id", "name", "driver"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "bucket": {"type": "string"}, "driver": {"enum": ["local", "s3"], "type": "string"}, "region": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "endpoint": {"type": "string"}, "rootPath": {"type": "string"}, "accessKey": {"type": "string"}, "secretKey": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
385302159694106625	prompt.delete	删除提示词主表（历史与运行锚点保留）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385056636764557312	online.kick	强制指定用户下线（提升令牌版本使该用户全部令牌失效，并断开其全部实时连接）	{"type": "object", "required": ["userId"], "properties": {"userId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-28 13:17:36.204862+00	2026-12-01 09:46:53.194989+00	f
234599166771724289	user.create	新增用户账号	{"type": "object", "required": ["userName", "password", "deptId", "postId"], "properties": {"tel": {"type": "string"}, "email": {"type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "gender": {"type": "integer"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "remark": {"type": "string"}, "status": {"type": "integer"}, "roleIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "nickname": {"type": "string"}, "password": {"type": "string"}, "userName": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724290	user.update	编辑用户信息	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "tel": {"type": "string"}, "email": {"type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "gender": {"type": "integer"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "remark": {"type": "string"}, "status": {"type": "integer"}, "roleIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "nickname": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724291	user.delete	删除用户账号	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
385302159698300929	prompt.status	启用 / 停用提示词（停用默认项时同步取消默认）	{"type": "object", "required": ["id", "status"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159702495232	prompt.rollback	回滚到指定版本（复制旧快照为新版本）	{"type": "object", "required": ["id", "versionNo"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "versionNo": {"type": "integer"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159702495233	prompt.preview	渲染预览提示词（复用后端渲染器，返回 token 估算）	{"type": "object", "properties": {"userContent": {"type": "string"}, "systemContent": {"type": "string"}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
386012601143922688	kb.read	查看知识库空间、目录与文档（按调用者可见空间过滤）	{"type": "object", "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
234599166771724293	menu.update	编辑菜单节点	{"type": "object", "required": ["id", "type", "name", "title"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "icon": {"type": "string"}, "meta": {"type": "object"}, "name": {"type": "string"}, "path": {"type": "string"}, "order": {"type": "integer"}, "title": {"type": "string"}, "status": {"type": "integer"}, "toolId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "componentPath": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724301	user.reset_password	重置用户登录密码	{"type": "object", "required": ["id", "password"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "password": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 07:51:23.933253+00	2026-12-01 09:46:53.194989+00	f
234599166771724302	dept.create	新增部门节点	{"type": "object", "required": ["name", "deptType"], "properties": {"pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "leader": {"type": "string"}, "status": {"type": "integer"}, "deptType": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724303	dept.update	编辑部门节点	{"type": "object", "required": ["id", "name", "deptType"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "leader": {"type": "string"}, "status": {"type": "integer"}, "deptType": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724304	dept.delete	删除部门节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724295	dict.type.create	新增字典类型	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724296	dict.type.update	编辑字典类型	{"type": "object", "required": ["id", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724297	dict.type.delete	删除字典类型	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
385302159698300928	prompt.default	设为默认提示词（事务内清空其它默认，并校验评测门禁）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
234599166771724294	menu.delete	删除菜单节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724314	post.create	新增岗位	{"type": "object", "required": ["name", "description"], "properties": {"name": {"type": "string"}, "sort": {"type": "integer"}, "status": {"type": "integer"}, "description": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724315	post.update	编辑岗位	{"type": "object", "required": ["id", "name", "description"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "sort": {"type": "integer"}, "status": {"type": "integer"}, "description": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724316	post.delete	删除岗位	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:00:53.393928+00	2026-12-01 09:46:53.194989+00	f
234599166771724300	dict.item.delete	删除字典项	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724309	role.data_scope	配置角色数据范围	{"type": "object", "required": ["id", "dataScope"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "deptIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "dataScope": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724311	tool.status	启停工具	{"type": "object", "required": ["id", "status"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": ["registered", "disabled"], "type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 12:34:31.056017+00	2026-12-01 09:46:53.194989+00	f
234599166771724292	menu.create	新增菜单节点	{"type": "object", "required": ["type", "name", "title"], "properties": {"pid": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "icon": {"type": "string"}, "meta": {"type": "object"}, "name": {"type": "string"}, "path": {"type": "string"}, "type": {"enum": ["dir", "menu", "button"], "type": "string"}, "order": {"type": "integer"}, "title": {"type": "string"}, "status": {"type": "integer"}, "toolId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "componentPath": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:20:44.742344+00	2026-12-01 09:46:53.194989+00	f
234599166771724305	role.create	新增角色	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "dataScope": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724306	role.update	编辑角色	{"type": "object", "required": ["id", "code", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "code": {"type": "string"}, "name": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724307	role.delete	删除角色	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
234599166771724308	role.grant	配置角色菜单与工具授权（整组覆盖，提交空数组表示清空）	{"type": "object", "required": ["id", "menuIds", "toolIds"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "menuIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "toolIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 08:18:56.029546+00	2026-12-01 09:46:53.194989+00	f
383250061028626432	user.list	分页查询用户（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383816697469079553	user.me	查询调用者本人的账号信息（部门、岗位、角色）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-26 03:56:03.027869+00	2026-12-01 09:46:53.194989+00	f
383250061053792257	menu.get	按 id 查询菜单节点	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061057986561	dict.type.get	按 id 查询字典类型	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
386012601152311296	kb.ask	在对话中检索知识库并返回引用（按调用者可见空间过滤）	{"type": "object", "required": ["query"], "properties": {"limit": {"type": "integer", "maximum": 20, "minimum": 1}, "query": {"type": "string"}, "spaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
234599166771724298	dict.item.create	新增字典项	{"type": "object", "required": ["typeId", "label", "value"], "properties": {"sort": {"type": "integer"}, "label": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
234599166771724299	dict.item.update	编辑字典项	{"type": "object", "required": ["id", "typeId", "label", "value"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "sort": {"type": "integer"}, "label": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 04:53:42.030453+00	2026-12-01 09:46:53.194989+00	f
383250061037015040	user.get	按 id 查询用户详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061041209344	role.list	查询调用者可见的角色清单（含授权数量）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061041209345	role.get	按 id 查询角色详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061045403648	dept.list	查询调用者可见的部门树	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061045403649	dept.get	按 id 查询部门详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061049597952	post.list	查询岗位清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061049597953	post.get	按 id 查询岗位详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061053792256	menu.list	查询菜单节点清单（目录 / 菜单 / 按钮）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061057986560	dict.type.list	查询字典类型清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061062180864	dict.item.list	按字典类型 id 或字典编码查询字典项	{"type": "object", "properties": {"code": {"type": "string"}, "typeId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375175	storage.get	按 id 查询存储连接详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375168	log.login.list	分页查询登录日志（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": [0, 1], "type": "integer"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "userName": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375169	log.oper.list	分页查询操作日志（按调用者数据范围收窄）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "action": {"type": "string"}, "module": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "operatorId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
383250061066375170	file.upload	上传文件（使用 multipart 上传接口，网关仅登记能力）	{"type": "object", "properties": {"storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375171	file.list	分页查询文件（按调用者数据范围收窄）	{"type": "object", "properties": {"mime": {"type": "string"}, "page": {"type": "integer", "minimum": 1}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}, "storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375172	file.get	按 id 查询文件详情	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375173	file.delete	删除文件（无其它引用时同时删除存储对象）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375174	storage.list	查询存储连接清单	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375176	storage.create	新增存储连接	{"type": "object", "required": ["name", "driver"], "properties": {"name": {"type": "string"}, "bucket": {"type": "string"}, "driver": {"enum": ["local", "s3"], "type": "string"}, "region": {"type": "string"}, "remark": {"type": "string"}, "status": {"type": "integer"}, "endpoint": {"type": "string"}, "rootPath": {"type": "string"}, "accessKey": {"type": "string"}, "secretKey": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
386012601152311297	kb.search	检索知识库切片并返回引用（按调用者可见空间过滤，引用可回链）	{"type": "object", "required": ["query"], "properties": {"limit": {"type": "integer", "maximum": 20, "minimum": 1}, "query": {"type": "string"}, "spaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
383250061062180865	tool.get	按 id 查询工具详情（含 schema）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 13:38:54.984924+00	2026-12-01 09:46:53.194989+00	f
384743800825843712	file.text.create	将文本或 Markdown 内容保存为文件（单文件不超过 1MB；同一上传人相同内容复用已有文件）	{"type": "object", "required": ["name", "content"], "properties": {"mime": {"type": "string"}, "name": {"type": "string"}, "content": {"type": "string"}, "storageId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	{"type": "object", "properties": {"id": {"type": "string"}, "hash": {"type": "string"}, "mime": {"type": ["string", "null"]}, "name": {"type": "string"}, "size": {"type": "integer"}}}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
383250061066375178	storage.delete	删除存储连接（默认连接或仍有文件引用时拒绝）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375179	storage.set_default	设为默认存储连接	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375180	storage.test	测试存储连接连通性	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 14:59:24.39463+00	2026-12-01 09:46:53.194989+00	f
383250061066375181	storage.settings.update	修改全局上传设置（单文件上限，单位 MB，全部存储连接共用）	{"type": "object", "required": ["maxUploadMb"], "properties": {"maxUploadMb": {"type": "integer", "maximum": 1024, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-23 15:24:24.535491+00	2026-12-01 09:46:53.194989+00	f
383250061066375182	config.list	分页查询配置参数（按参数键 / 名称筛选）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375183	config.get	按 key 查询启用中的配置参数（读取命中缓存）	{"type": "object", "required": ["key"], "properties": {"key": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375184	config.create	新增配置参数（参数键唯一且创建后不可修改）	{"type": "object", "required": ["key", "name"], "properties": {"key": {"type": "string"}, "name": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375186	config.delete	删除配置参数（同时使该键缓存失效）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383250061066375185	config.update	编辑配置参数（写成功后使该键缓存失效）	{"type": "object", "required": ["id", "name"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "value": {"type": "string"}, "remark": {"type": "string"}, "status": {"enum": [0, 1], "type": "integer"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 03:30:10.572048+00	2026-12-01 09:46:53.194989+00	f
383512613696442369	message.push	向在线用户推送系统通知（全部在线或指定多个用户，经实时通道 system.notice 下发）	{"type": "object", "required": ["scope", "title", "content"], "properties": {"type": {"enum": [0, 1, 2], "type": "integer"}, "level": {"enum": ["info", "success", "warning", "error"], "type": "string"}, "scope": {"enum": ["all", "users"], "type": "string"}, "title": {"type": "string"}, "content": {"type": "string"}, "userIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}}	\N	both	\N	macro	0.1.0	registered	2026-11-24 10:42:51.17267+00	2026-12-01 09:46:53.194989+00	f
383816697469079552	llm.chat	与大模型对话（经实时通道 chat.message 发起，按 requestId 流式回填 chat.delta / chat.done；conversationId 缺省时新建会话并通过 chat.started 下发 id）	{"type": "object", "required": ["content"], "properties": {"content": {"type": "string"}, "conversationId": {"type": "string"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-25 03:10:31.642743+00	2026-12-01 09:46:53.194989+00	f
385302159681523712	prompt.list	查询提示词清单（按名称 / 编码与状态筛选）	{"type": "object", "properties": {"status": {"enum": [0, 1], "type": "integer"}, "keyword": {"type": "string"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159689912320	prompt.get	按 id 查询提示词详情与版本历史	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159689912321	prompt.create	新增提示词（生成 v1 与 create 历史）	{"type": "object", "required": ["code", "name"], "properties": {"code": {"type": "string"}, "name": {"type": "string"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "description": {"type": "string"}, "userContent": {"type": "string"}, "systemContent": {"type": "string"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159694106624	prompt.update	编辑提示词（body 带 versionNo 乐观锁，生成新版本）	{"type": "object", "required": ["id", "name", "versionNo"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "name": {"type": "string"}, "postId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [0, 1], "type": "integer"}, "versionNo": {"type": "integer"}, "description": {"type": "string"}, "userContent": {"type": "string"}, "systemContent": {"type": "string"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "customVariables": {"type": "object"}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
385302159706689536	prompt.eval	对提示词当前版本运行显式评测并归档报告	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-11-29 05:33:13.433205+00	2026-12-01 09:46:53.194989+00	f
386012601156505600	kb.doc.create	在知识库目录下新建文档记录（正文解析与索引由摄取任务完成）	{"type": "object", "required": ["spaceId", "folderId", "title", "docType"], "properties": {"title": {"type": "string"}, "fileId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "docType": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601160699904	kb.doc.update	更新知识库文档标题与所属目录	{"type": "object", "required": ["spaceId", "docId", "folderId", "title"], "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "title": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601160699905	kb.doc.delete	删除知识库文档并同步切片（需要空间管理等级）	{"type": "object", "required": ["spaceId", "docId"], "properties": {"docId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601164894208	kb.folder.manage	新建 / 移动 / 重命名 / 删除知识库目录（需要空间管理等级）	{"type": "object", "required": ["spaceId", "action"], "properties": {"name": {"type": "string"}, "sort": {"type": "integer"}, "action": {"enum": ["create", "update", "delete"], "type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "parentId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601169088512	kb.ingest	上传文件并入库（前端确认后调用；不暴露给大模型，避免静默入库）	{"type": "object", "required": ["spaceId", "folderId", "fileId"], "properties": {"title": {"type": "string"}, "fileId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "docType": {"type": "string"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601173282816	kb.space.manage	新建部门 / 公司空间、编辑空间设置与删除空间	{"type": "object", "required": ["action"], "properties": {"name": {"type": "string"}, "action": {"enum": ["create", "update", "status", "delete"], "type": "string"}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "status": {"enum": [1, 2], "type": "integer"}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "spaceType": {"enum": ["personal", "department", "company"], "type": "string"}, "description": {"type": "string"}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386012601173282817	kb.grant.manage	查询 / 整体替换知识空间授权（四档累计，角色为唯一授权来源）	{"type": "object", "required": ["spaceId"], "properties": {"grants": {"type": "array", "items": {"type": "object", "required": ["roleId", "grantLevel"], "properties": {"roleId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "grantLevel": {"enum": [1, 2, 3, 4], "type": "integer"}}}}, "spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
385440582450941952	finance.account.list	查询财务科目清单（收入 / 费用两类）	{"type": "object", "properties": {}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
386024697336303617	agent.publish	发布 Agent 草稿版本或回滚到历史版本（复制为新版本号后发布）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "versionId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
386024697340497920	agent.disable	停用 Agent：阻止新 run，在途 run 继续	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
385440582463524864	finance.voucher.get	按 id 查询财务凭证详情（范围外按不存在返回）	{"type": "object", "required": ["id"], "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
385440582467719168	finance.budget.list	查询部门预算（按调用者数据范围收窄；金额单位为元）	{"type": "object", "properties": {"deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
386012601164894209	kb.summary.edit	编辑目录概要（llm_wiki 只生成草稿，人工可编辑）	{"type": "object", "required": ["spaceId", "folderId", "summary"], "properties": {"spaceId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "summary": {"type": "string"}, "folderId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 04:36:15.877137+00	2026-12-01 09:46:53.194989+00	f
386024697327915008	agent.read	查询 Agent 清单、版本历史与当前发布版本	{"type": "object", "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
386024697336303616	agent.edit	创建 Agent 与草稿版本（不改变当前发布版本）	{"type": "object", "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "code": {"type": "string"}, "name": {"type": "string"}, "kbSpaceIds": {"type": "array", "items": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}, "description": {"type": "string"}, "modelConfig": {"type": "object"}, "toolWhitelist": {"type": "array", "items": {"type": "string"}}, "promptVersionId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}}}	\N	api	\N	macro	0.1.0	registered	2026-12-01 05:24:19.829597+00	2026-12-01 09:46:53.194989+00	f
385056636760363008	online.list	查询当前节点的实时连接用户（按用户聚合，含连接数、IP、User-Agent 与连接时间）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "keyword": {"type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	api	\N	macro	0.1.0	registered	2026-11-28 13:17:36.204862+00	2026-12-01 09:46:53.194989+00	f
384743800825843713	util.compute	确定性计算与转换工具，op 选择具体操作：time.now / time.to_millis / time.format / calc.eval / json.pointer / regex.extract / regex.replace / codec.base64_encode / codec.base64_decode / codec.url_encode / codec.url_decode / codec.hex_encode / codec.hex_decode / hash.sha256 / uuid.v4	{"type": "object", "required": ["op"], "properties": {"op": {"enum": ["time.now", "time.to_millis", "time.format", "calc.eval", "json.pointer", "regex.extract", "regex.replace", "codec.base64_encode", "codec.base64_decode", "codec.url_encode", "codec.url_decode", "codec.hex_encode", "codec.hex_decode", "hash.sha256", "uuid.v4"], "type": "string"}, "count": {"type": "integer", "maximum": 100, "minimum": 1, "description": "uuid.v4 生成数量，缺省 1"}, "input": {"type": "string", "description": "主输入：表达式、文本、JSON 或毫秒时间戳"}, "format": {"type": "string", "description": "chrono 时间格式串，缺省 %Y-%m-%d %H:%M:%S"}, "pattern": {"type": "string", "description": "正则表达式（regex.* 必填）"}, "pointer": {"type": "string", "description": "RFC 6901 JSON Pointer（json.pointer 必填）"}, "replacement": {"type": "string", "description": "正则替换内容，支持 $1 分组引用"}, "offsetMinutes": {"type": "integer", "maximum": 840, "minimum": -720, "description": "时区偏移分钟，缺省 0（UTC）"}}}	{"type": "object", "description": "结果字段随 op 变化"}	both	\N	macro	0.1.0	registered	2026-11-27 16:34:30.303921+00	2026-12-01 09:46:53.194989+00	f
385440582459330560	finance.voucher.list	分页查询财务凭证（按调用者数据范围收窄；金额单位为元）	{"type": "object", "properties": {"page": {"type": "integer", "minimum": 1}, "deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省不过滤"}, "category": {"enum": ["revenue", "expense"], "type": "string"}, "pageSize": {"type": "integer", "maximum": 100, "minimum": 1}}}	\N	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
385440582471913472	finance.report.dept_summary	部门财务汇总（生成财务报告的首选工具）：按部门汇总指定期间的收入、费用、利润与预算执行，金额单位为元，自动按调用者数据范围收窄。每个部门行只统计该部门自身，不含下级；需要本部门及下级时不要传 deptId。	{"type": "object", "properties": {"deptId": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "period": {"type": "string", "description": "会计期间 YYYY-MM，缺省当前月"}}}	{"type": "object", "properties": {"unit": {"type": "string"}, "total": {"type": "object"}, "period": {"type": "string"}, "departments": {"type": "array", "items": {"type": "object"}}}}	both	\N	macro	0.1.0	registered	2026-11-29 14:43:15.993484+00	2026-12-01 09:46:53.194989+00	f
910000000000000022	prompt.release	提示词灰度：按版本与比例放量，支持停止、转正与一键回滚	{"type": "object", "properties": {"id": {"oneOf": [{"type": "integer"}, {"type": "string"}]}, "action": {"type": "string", "enum": ["start", "stop", "promote", "rollback"]}, "versionNo": {"type": "integer"}, "baselineVersionNo": {"type": "integer"}, "percent": {"type": "integer", "minimum": 1, "maximum": 99}}, "required": ["id", "action"]}	\N	api	\N	macro	0.1.0	registered	2026-12-03 00:00:00+00	2026-12-03 00:00:00+00	f
\.
INSERT INTO public.sys_tool (id, name, description, input_schema, output_schema, exposure, route, source, version, status, created_at, updated_at, super_only)
SELECT id, name, description, input_schema, output_schema, exposure, route, source, version, status, created_at, updated_at, super_only
FROM seed_sys_tool
ON CONFLICT (name) DO NOTHING;
UPDATE public.sys_tool t SET status = 'disabled', updated_at = now()
WHERE t.source = 'macro' AND NOT EXISTS (SELECT 1 FROM seed_sys_tool s WHERE s.name = t.name);
DROP TABLE seed_sys_tool;

-- 2. 提示词管理菜单：页面 + 按钮（按钮按工具名绑定，不产生授权）
INSERT INTO public.sys_menu (id, pid, type, name, title, path, component_path, icon, sort, meta, status)
SELECT 910000000000000010, (SELECT id FROM public.sys_menu WHERE name = 'setting' AND type = 'dir' LIMIT 1),
       'menu', 'promptSetting', '提示词管理', '/setting/prompt', '/setting/prompt/index.vue', 'icon-park-outline:robot', 12, '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'setting' AND type = 'dir');

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000011, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptList', '查询提示词', 1,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.list' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptList')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.list' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.list' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000012, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptGet', '查询提示词详情', 2,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.get' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptGet')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.get' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.get' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000013, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptCreate', '新增提示词', 3,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.create' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptCreate')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.create' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.create' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000014, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptUpdate', '编辑提示词', 4,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.update' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptUpdate')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.update' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.update' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000015, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptDelete', '删除提示词', 5,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.delete' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptDelete')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.delete' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.delete' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000016, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptDefault', '设为默认', 6,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.default' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptDefault')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.default' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.default' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000017, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptStatus', '启停提示词', 7,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.status' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptStatus')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.status' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.status' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000018, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptRollback', '回滚版本', 8,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.rollback' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptRollback')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.rollback' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.rollback' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000019, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptPreview', '预览提示词', 9,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.preview' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptPreview')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.preview' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.preview' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000020, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptEval', '运行评测', 10,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.eval' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptEval')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.eval' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.eval' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000021, (SELECT id FROM public.sys_menu WHERE name = 'promptSetting' LIMIT 1),
       'button', 'promptRelease', '灰度发布', 11,
       (SELECT id FROM public.sys_tool WHERE name = 'prompt.release' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptRelease')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'prompt.release' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'promptSetting')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'prompt.release' LIMIT 1));

-- 3. 知识库菜单：目录 + 管理页 + 按钮（按钮按工具名绑定，不产生授权）
INSERT INTO public.sys_menu (id, pid, type, name, title, path, icon, sort, meta, status)
SELECT 910000000000000030, NULL, 'dir', 'knowledge', '知识库', '/knowledge', 'icon-park-outline:book-one', 20, '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledge');
INSERT INTO public.sys_menu (id, pid, type, name, title, path, component_path, sort, meta, status)
SELECT 910000000000000031, (SELECT id FROM public.sys_menu WHERE name = 'knowledge' AND type = 'dir' LIMIT 1),
       'menu', 'knowledgeLibrary', '知识库管理', '/knowledge/library', '/knowledge/index.vue', 1, '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledge' AND type = 'dir');

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000032, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbRead', '查看知识库', 1,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.read' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbRead')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.read' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.read' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000033, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbAsk', '检索知识库', 2,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.ask' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbAsk')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.ask' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.ask' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000034, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbDocCreate', '新建文档', 3,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.create' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbDocCreate')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.doc.create' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.create' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000035, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbDocUpdate', '编辑文档', 4,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.update' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbDocUpdate')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.doc.update' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.update' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000036, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbDocDelete', '删除文档', 5,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.delete' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbDocDelete')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.doc.delete' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.doc.delete' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000037, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbFolderManage', '目录管理', 6,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.folder.manage' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbFolderManage')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.folder.manage' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.folder.manage' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000038, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbSummaryEdit', '编辑目录概要', 7,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.summary.edit' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbSummaryEdit')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.summary.edit' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.summary.edit' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000039, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbIngest', '上传入库', 8,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.ingest' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbIngest')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.ingest' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.ingest' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000040, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbSpaceManage', '空间管理', 9,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.space.manage' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbSpaceManage')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.space.manage' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.space.manage' LIMIT 1));

INSERT INTO public.sys_menu (id, pid, type, name, title, sort, tool_id, meta, status)
SELECT 910000000000000041, (SELECT id FROM public.sys_menu WHERE name = 'knowledgeLibrary' LIMIT 1),
       'button', 'kbGrantManage', '授权管理', 10,
       (SELECT id FROM public.sys_tool WHERE name = 'kb.grant.manage' AND status = 'registered' LIMIT 1),
       '{}'::jsonb, 1
WHERE NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'kbGrantManage')
  AND EXISTS (SELECT 1 FROM public.sys_tool WHERE name = 'kb.grant.manage' AND status = 'registered')
  AND EXISTS (SELECT 1 FROM public.sys_menu WHERE name = 'knowledgeLibrary')
  AND NOT EXISTS (SELECT 1 FROM public.sys_menu WHERE tool_id = (SELECT id FROM public.sys_tool WHERE name = 'kb.grant.manage' LIMIT 1));

-- 4. 种子提示词与版本快照（is_default 保持与初始化快照一致）
INSERT INTO public.sys_prompt (id, code, name, description, system_content, user_content, custom_variables, status, is_default, version_no, created_by, updated_by, created_at, updated_at, post_id, tool_whitelist)
SELECT 910000000000000050, 'default', '默认助手', '系统初始化提示词',
       '你是企业智能助手，请基于可用工具与知识库回答问题；不确定时明确说明，不要编造来源。',
       '', '{}'::jsonb, 1, false, 1, NULL, NULL, now(), now(), NULL, NULL
WHERE NOT EXISTS (SELECT 1 FROM public.sys_prompt WHERE code = 'default');
INSERT INTO public.sys_prompt_history (id, prompt_id, version_no, action, snapshot, operator_user_id, remark, created_at)
SELECT 910000000000000051, p.id, 1, 'create',
       '{"code": "default", "name": "默认助手", "postId": null, "status": 1, "isDefault": false, "versionNo": 1, "description": "系统初始化提示词", "userContent": "", "systemContent": "你是企业智能助手，请基于可用工具与知识库回答问题；不确定时明确说明，不要编造来源。", "toolWhitelist": null, "customVariables": {}}'::jsonb,
       NULL, NULL, now()
FROM public.sys_prompt p
WHERE p.code = 'default'
  AND NOT EXISTS (SELECT 1 FROM public.sys_prompt_history h WHERE h.prompt_id = p.id AND h.version_no = 1);

-- 5. 默认 Agent 与知识库 Agent（引用种子提示词版本，不复制正文）
INSERT INTO public.llm_agent (id, code, name, description, status, current_version_id, created_by, created_at, updated_by, updated_at)
SELECT 910000000000000060, 'default', '默认助手', '通用对话助手，不限制工具与知识空间', 1, NULL, 0, now(), 0, now()
WHERE NOT EXISTS (SELECT 1 FROM public.llm_agent WHERE code = 'default');
INSERT INTO public.llm_agent (id, code, name, description, status, current_version_id, created_by, created_at, updated_by, updated_at)
SELECT 910000000000000062, 'llm-wiki', '知识库助手', '基于调用者可见空间检索知识库并返回引用', 1, NULL, 0, now(), 0, now()
WHERE NOT EXISTS (SELECT 1 FROM public.llm_agent WHERE code = 'llm-wiki');
INSERT INTO public.llm_agent_version (id, agent_id, version_no, prompt_version_id, tool_whitelist, kb_space_ids, model_config, status, published_by, published_at, created_by, created_at)
SELECT 910000000000000061, a.id, 1,
       (SELECT h.id FROM public.sys_prompt_history h JOIN public.sys_prompt p ON p.id = h.prompt_id WHERE p.code = 'default' AND h.version_no = 1 ORDER BY h.id DESC LIMIT 1),
       NULL, NULL, '{}'::jsonb, 1, 0, now(), 0, now()
FROM public.llm_agent a WHERE a.code = 'default'
  AND EXISTS (SELECT 1 FROM public.sys_prompt_history h JOIN public.sys_prompt p ON p.id = h.prompt_id WHERE p.code = 'default' AND h.version_no = 1)
  AND NOT EXISTS (SELECT 1 FROM public.llm_agent_version v WHERE v.agent_id = a.id AND v.version_no = 1);

INSERT INTO public.llm_agent_version (id, agent_id, version_no, prompt_version_id, tool_whitelist, kb_space_ids, model_config, status, published_by, published_at, created_by, created_at)
SELECT 910000000000000063, a.id, 1,
       (SELECT h.id FROM public.sys_prompt_history h JOIN public.sys_prompt p ON p.id = h.prompt_id WHERE p.code = 'default' AND h.version_no = 1 ORDER BY h.id DESC LIMIT 1),
       '["kb.search", "memory.save", "memory.search"]'::jsonb, NULL, '{}'::jsonb, 1, 0, now(), 0, now()
FROM public.llm_agent a WHERE a.code = 'llm-wiki'
  AND EXISTS (SELECT 1 FROM public.sys_prompt_history h JOIN public.sys_prompt p ON p.id = h.prompt_id WHERE p.code = 'default' AND h.version_no = 1)
  AND NOT EXISTS (SELECT 1 FROM public.llm_agent_version v WHERE v.agent_id = a.id AND v.version_no = 1);

UPDATE public.llm_agent a SET current_version_id = v.id, status = 1, updated_at = now()
FROM public.llm_agent_version v
WHERE a.code = 'default' AND v.agent_id = a.id AND v.version_no = 1 AND a.current_version_id IS NULL;
UPDATE public.llm_agent a SET current_version_id = v.id, status = 1, updated_at = now()
FROM public.llm_agent_version v
WHERE a.code = 'llm-wiki' AND v.agent_id = a.id AND v.version_no = 1 AND a.current_version_id IS NULL;

-- 6. 默认本地存储与上传设置（root_path 与 max_upload_mb 需与 config/app.toml 保持一致）
INSERT INTO public.sys_storage (id, name, driver, root_path, endpoint, region, bucket, access_key, secret_key, is_default, status, remark, created_at, updated_at)
SELECT 910000000000000070, '本地存储', 'local', 'data/files', NULL, NULL, NULL, NULL, NULL,
       NOT EXISTS (SELECT 1 FROM public.sys_storage WHERE is_default), 1, '系统初始化创建的本地存储连接', now(), now()
WHERE NOT EXISTS (SELECT 1 FROM public.sys_storage WHERE name = '本地存储');
INSERT INTO public.sys_storage_setting (id, max_upload_mb, update_by, updated_at)
SELECT 1, 10, NULL, now() WHERE NOT EXISTS (SELECT 1 FROM public.sys_storage_setting);

-- 7. 站内信持久化（M13）：推送按接收人落库，供通知中心回看与未读数统计
CREATE TABLE IF NOT EXISTS public.sys_message (
    id bigint NOT NULL,
    user_id bigint NOT NULL REFERENCES public.sys_user(id) ON DELETE CASCADE,
    sender_id bigint,
    category smallint DEFAULT 0 NOT NULL,
    level character varying(16) DEFAULT 'info' NOT NULL,
    title character varying(128) NOT NULL,
    content text NOT NULL,
    read_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_sys_message PRIMARY KEY (id),
    CONSTRAINT ck_sys_message_category CHECK (category IN (0, 1, 2)),
    CONSTRAINT ck_sys_message_level CHECK (level IN ('info', 'success', 'warning', 'error'))
);

COMMENT ON TABLE public.sys_message IS '站内信：推送按接收人落库，通知中心读取并维护已读状态';
COMMENT ON COLUMN public.sys_message.id IS '消息主键（雪花 id）';
COMMENT ON COLUMN public.sys_message.user_id IS '接收人 id；读取与已读操作强制按本人过滤';
COMMENT ON COLUMN public.sys_message.sender_id IS '发送人 id；系统触发时为空';
COMMENT ON COLUMN public.sys_message.category IS '分组：0=通知，1=消息，2=待办';
COMMENT ON COLUMN public.sys_message.level IS '级别：info / success / warning / error';
COMMENT ON COLUMN public.sys_message.title IS '标题';
COMMENT ON COLUMN public.sys_message.content IS '正文';
COMMENT ON COLUMN public.sys_message.read_at IS '已读时间；空表示未读';
COMMENT ON COLUMN public.sys_message.created_at IS '创建时间';

CREATE INDEX IF NOT EXISTS idx_sys_message_user_unread
    ON public.sys_message (user_id, read_at);
CREATE INDEX IF NOT EXISTS idx_sys_message_user_time
    ON public.sys_message (user_id, created_at DESC);

-- 8. 模型元数据（R2/R3）：启动期加载为内存清单，按模型计价并支持降级链
--    provider / base_url / api_key_env 留空表示沿用 config/app.toml 的 [llm] 配置
CREATE TABLE IF NOT EXISTS public.llm_model (
    id bigint NOT NULL,
    name character varying(128) NOT NULL,
    provider character varying(32) DEFAULT '' NOT NULL,
    base_url text DEFAULT '' NOT NULL,
    api_key_env character varying(64) DEFAULT '' NOT NULL,
    price_input_micros bigint DEFAULT 0 NOT NULL,
    price_output_micros bigint DEFAULT 0 NOT NULL,
    fallback_order integer DEFAULT 0 NOT NULL,
    status smallint DEFAULT 1 NOT NULL,
    remark text,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT pk_llm_model PRIMARY KEY (id),
    CONSTRAINT uk_llm_model_name UNIQUE (name),
    CONSTRAINT ck_llm_model_status CHECK (status IN (0, 1)),
    CONSTRAINT ck_llm_model_price CHECK (price_input_micros >= 0 AND price_output_micros >= 0)
);

COMMENT ON TABLE public.llm_model IS '模型元数据：启动期加载为内存清单，按模型单价计费并供多模型路由降级';
COMMENT ON COLUMN public.llm_model.id IS '主键（雪花 id）';
COMMENT ON COLUMN public.llm_model.name IS '模型名，作为路由键；须与请求或默认模型一致';
COMMENT ON COLUMN public.llm_model.provider IS '提供方标识；空表示沿用 [llm].provider';
COMMENT ON COLUMN public.llm_model.base_url IS '自定义端点；空表示沿用 [llm].base_url';
COMMENT ON COLUMN public.llm_model.api_key_env IS 'API Key 环境变量名；空表示沿用 [llm].api_key_env';
COMMENT ON COLUMN public.llm_model.price_input_micros IS '输入单价：每百万 token 的微元数';
COMMENT ON COLUMN public.llm_model.price_output_micros IS '输出单价：每百万 token 的微元数';
COMMENT ON COLUMN public.llm_model.fallback_order IS '降级顺序：数值小的优先，相同时按名称排序';
COMMENT ON COLUMN public.llm_model.status IS '启用状态：1=启用，0=停用；停用模型不参与路由';

-- 默认模型种子：与 config/app.toml 的 [llm].model 保持一致；提供方与端点沿用配置
INSERT INTO public.llm_model
    (id, name, provider, base_url, api_key_env,
     price_input_micros, price_output_micros, fallback_order, status, remark, created_at, updated_at)
SELECT 910000000000000080, 'Qwen/Qwen3.8-27B', '', '', '',
       500000, 2000000, 0, 1, '默认模型：提供方与端点沿用 [llm] 配置', now(), now()
WHERE NOT EXISTS (SELECT 1 FROM public.llm_model WHERE name = 'Qwen/Qwen3.8-27B');
