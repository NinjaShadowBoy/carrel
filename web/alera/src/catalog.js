// Every model: id | name | width | depth | colour | what it stands for | words that select it.
// A word followed by ^ wins over ordinary words, a word followed by ~ is only used when nothing else fits.
export const CATALOG = {};
export const CATEGORIES = [];
const add = (key, title, rows) => {
  CATEGORIES.push({ key, title, ids: [] });
  for (const row of rows.trim().split('\n')) {
    const [id, name, w, d, color, about, words = ''] = row.split('|').map(s => s.trim());
    const alias = {};
    for (const raw of [id.replace(/-/g, ' '), ...words.split(',')]) {
      const s = raw.trim(); if (!s) continue;
      alias[s.replace(/[\^~]$/, '')] = s.endsWith('^') ? 5 : s.endsWith('~') ? 1 : 3;
    }
    CATALOG[id] = { id, name, w: +w, d: +d, color, about, alias, cat: key };
    CATEGORIES.at(-1).ids.push(id);
  }
};

add('people', 'People', `
user|User|1.3|1.3|blue|A person using an application|person,actor,client,end user,human,utilisateur,personne,visitor,member,patient,student,driver,reader,player,subscriber,employee,staff member,colleague,alice,bob,john,jane,eve,charlie,salarié,employé
users|User group|1.9|1.5|blue|A group of users with the same role|people,customers,clients,team,audience,crowd,utilisateurs,visitors,members,students,employees,staff,subscribers
customer|Customer|1.3|1.3|gold|A buyer placing or tracking an order|buyer,shopper,consumer,acheteur,guest
admin|Administrator|1.3|1.3|coral|An operator managing access and settings|administrator,operator,manager,owner,administrateur,moderator,supervisor,sysadmin,sre,technician,agent technique
developer|Developer|1.6|1.5|violet|An engineer building or maintaining software|dev,engineer,programmer,développeur,data scientist,analyst,designer,accountant,author,editor,writer
support|Support agent|1.3|1.3|teal|A representative handling customer requests|support agent,call center,call centre,help desk,helpdesk,operator desk,receptionist,sales rep,teller,doctor
attacker|Attacker|1.3|1.3|red|A person or bot attempting unauthorized access|hacker,intruder,malicious user,adversary,threat,bot net,botnet`);

add('devices', 'Devices and screens', `
phone|Phone|1.2|1.2|teal|A smartphone or mobile app|mobile,mobile app^,smartphone,ios,iphone,android,expo,react native,flutter,ios app,android app,app mobile,application mobile,téléphone,native app
tablet|Tablet|1.5|1.2|teal|A touchscreen for fieldwork or self-service kiosks|ipad,kiosk,tablette,waiter pad
laptop|Laptop|1.5|1.4|blue|A portable workstation for remote work|notebook,portable,workstation,macbook
desktop|Desktop computer|1.7|1.4|blue|A workstation running an installed application|pc,desktop app,computer,ordinateur,electron,thick client,fat client
browser|Web browser|1.8|1.1|blue|A website or app running in a browser|web,web app^,webapp,website,web site,web application,frontend,front end,spa,single page application,ui,web ui,portal,dashboard app,react,next.js,vue,angular,svelte,site web,web client,admin console,back office,admin panel,landing page,html,storefront,pwa,static site,page
tv|Television|1.8|1.1|violet|A shared display for video or signage|television,smart tv,display,signage,screen
watch|Smartwatch|1.1|1.1|coral|A wearable device for alerts and health data|smart watch,smartwatch,wearable
pos|Point of sale|1.4|1.3|gold|A checkout terminal for in-store sales|till,cash register,point of sale,terminal de paiement,checkout counter,caisse
printer|Printer|1.4|1.2|slate|A device that prints receipts, labels or documents|print,imprimante,fax,scanner
camera|Camera|1.2|1.2|slate|A source of live video or still images|cctv,webcam,security camera,video camera,caméra,ip camera
sensor|Sensor|1.1|1.1|green|A device that reports physical measurements|iot,iot device,iot sensor,thermometer,meter,probe,beacon,capteur,telemetry device,device,devices
board|Controller board|1.4|1.2|green|An embedded controller running firmware|arduino,raspberry pi,microcontroller,esp32,embedded,plc,firmware,controller board,fpga
car|Car|1.9|1.2|coral|A vehicle reporting location or telemetry|vehicle,taxi,voiture,fleet,connected car
badge|Badge reader|1.1|1.1|teal|A device that checks entry credentials|time clock,badge reader,access control,rfid,nfc,turnstile,pointeuse,attendance`);

add('compute', 'Computing', `
server|Server|1.3|1.4|blue|A single host running applications|host,machine,bare metal,backend^,back end,web server,app server,application server,ec2,vps,serveur,instance,compute,droplet
servers|Server cluster|2.4|1.4|blue|A pool of hosts sharing a workload|cluster,server farm,fleet of servers,auto scaling group,autoscaling,data center,datacenter,data centre,ecs,fargate,serveurs,replica set
gpu|GPU server|1.4|1.4|violet|A host for parallel computation or model training|gpu server,gpus,gpu cluster,nvidia,inference server,accelerator,tpu
service|Service|1.3|1.3|blue|An application with one defined responsibility|service~,microservice,micro service,app~,application~,system~,système~,core~,engine~,module~,manager service,processor~,handler~
microservices|Microservices|1.9|1.6|blue|A set of independently deployed services|services,micro services,replicas,instances
monolith|Monolith|1.4|1.3|slate|An application deployed as a single unit|legacy system,legacy app,legacy,erp,core system,core banking
api|API|1.4|1.2|teal|An interface for requests from other applications|rest api,api server,rest,graphql,grpc,web api,endpoint,backend api^,bff,http api,soap,trpc,fastapi,express
function|Serverless function|1.2|1.2|gold|A unit of code triggered by an event|lambda,serverless,cloud function,faas,edge function,azure function,trigger,fonction
worker|Worker|1.4|1.2|slate|A process that handles jobs in the background|worker^,background worker^,background job,job,jobs,consumer,batch,batch job,processor,task runner,celery,sidekiq,etl,daemon,background,tâche de fond,pipeline worker,scraper,crawler,transformer
scheduler|Scheduler|1.2|1.2|gold|A service that starts jobs at scheduled times|cron,cron job,cronjob,timer,clock,planificateur,airflow,orchestrator~
container|Container|1.7|1.1|blue|An isolated process with packaged dependencies|docker,docker container,image container,podman,conteneur,oci
pod|Pod|1.3|1.3|blue|A Kubernetes workload with one or more containers|pods,replica pod,sidecar,deployment,daemonset,statefulset
kubernetes|Kubernetes cluster|2.4|2.1|blue|A cluster that schedules pods across nodes|kubernetes cluster^,k8s^,k8s cluster^,eks,gke,aks,openshift,k3s,control plane,swarm,nomad
node|Worker node|1.5|1.3|slate|A machine that runs Kubernetes pods|worker node,k8s node,kubelet,blade
vm|Virtual machine|1.4|1.3|violet|A virtual host with its own operating system|virtual machine^,hypervisor,vmware,virtualbox,proxmox,machine virtuelle
mainframe|Mainframe|1.9|1.3|slate|A central system for high-volume transaction processing|as400,as 400,cobol,ibm z,z os,midrange
edge|Edge device|1.3|1.2|teal|A computer that processes data near its source|edge device,edge node,edge computing,on premise box,appliance,edge gateway`);

add('network', 'Networking', `
load-balancer|Load balancer|1.7|1.4|teal|A service that distributes requests across servers|loadbalancer^,balancer^,lb,elb,alb,nlb,haproxy^,ingress,répartiteur de charge^,traffic manager
gateway|API gateway|1.7|1.2|teal|An entry point that enforces API policies|api gateway^,ingress gateway,entry point,kong,apigee,passerelle^,gateway~
proxy|Proxy|1.6|1.2|blue|An intermediary that forwards client requests|reverse proxy^,forward proxy,nginx,envoy,traefik,caddy,squid,relay,sidecar proxy
firewall|Firewall|1.6|1.1|coral|A filter that allows or blocks network traffic|waf^,web application firewall,security group,packet filter,pare feu,iptables,ddos protection
router|Router|1.4|1.2|slate|A device that forwards packets between networks|wifi,wi fi,nat,nat gateway^,modem,access point,internet gateway,routeur,transit gateway,wlan
switch|Network switch|1.6|1.1|slate|A device that connects hosts on a LAN|network switch,ethernet,lan,hub,patch panel,commutateur,vlan
dns|DNS|1.3|1.3|gold|A service that resolves domain names|route53,domain name,name server,nameserver,domain,resolver,service discovery,service registry,consul,eureka
cdn|CDN|1.7|1.6|violet|A network that caches content near users|content delivery network,cloudfront,cloudflare,akamai,fastly,edge cache,static assets
internet|Internet|1.5|1.5|blue|A public network connecting independent systems|world wide web,www,public internet,network,wan,globe,réseau,public
cloud|Cloud|1.8|1.3|blue|An environment for hosted infrastructure and services|aws,gcp,azure,public cloud,saas,cloud provider,nuage,vpc,private cloud,hosting
vpn|VPN|1.7|1.2|green|An encrypted tunnel between devices or networks|tunnel,wireguard,openvpn,private link,ipsec,direct connect,vpn gateway^,bastion
tower|Radio tower|1.3|1.3|coral|A base station for wireless devices|cell tower,antenna,5g,4g,lte,base station,telecom,mobile network,operator network,telco,ussd,lorawan
satellite|Satellite|1.5|1.3|slate|A communication link or GPS signal source|gps,starlink,gnss,space
mesh|Service mesh|1.7|1.5|violet|A layer that manages traffic between services|service mesh^,istio,linkerd,peer to peer,p2p`);

add('data', 'Data', `
database|Database|1.4|1.4|teal|A store for application records and transactions|db^,sql,postgres^,postgresql^,mysql^,mariadb^,sqlite^,sql server^,oracle database^,relational database,rds^,aurora^,data store,datastore,store~,base de données^,storage~,repository~,persistence,supabase,cockroachdb^,planetscale,records
replica|Database replica|2|1.5|teal|A database copy for reads or failover|read replica^,standby,database cluster,replicated database,primary and replica,follower,failover database^
document-db|Document database|1.4|1.3|green|A store for documents with nested fields|mongodb^,mongo^,nosql^,dynamodb^,dynamo^,couchdb^,firestore^,document database^,cassandra^,cosmos db^,cosmosdb^,key value store,firebase,hbase
cache|Cache|1.3|1.2|coral|A temporary store for frequently requested data|redis^,memcached^,valkey^,in memory,memory,session store,sessions,mémoire cache,hazelcast,buffer
bucket|Object storage|1.5|1.5|gold|A store for files retrieved by key|s3^,object storage^,object store^,blob storage^,blob store^,blob,minio^,gcs,cloud storage^,media storage,file storage^,uploads,images storage,document storage^,assets,r2,stockage
disk|Disk|1.4|1.3|slate|A storage volume attached to a host|hard drive,volume,ssd,hdd,block storage^,persistent volume^,nas,san,ebs,disque,nfs,efs,file system^,filesystem^,local storage
files|File archive|1.2|1.3|slate|An archive of documents organized by folder|archive,archives,folder,folders,file share,filing cabinet,sharepoint,dossier,document management,dms,records archive
warehouse|Data warehouse|1.9|1.5|violet|A store for structured data and analytical queries|data warehouse^,bigquery^,redshift^,snowflake^,olap^,clickhouse^,data mart,databricks^,entrepôt de données^,dwh^,duckdb^,synapse
lake|Data lake|2|1.6|teal|A repository for raw data in multiple formats|data lake^,lakehouse^,hadoop,hdfs,delta lake^,raw data,iceberg
search|Search index|1.5|1.3|gold|An index for keyword and full-text queries|elasticsearch^,opensearch^,elastic,algolia,solr,lucene,search engine^,search index^,index,meilisearch^,typesense,recherche,full text search^
vector-db|Vector database|1.5|1.5|violet|A store for finding similar embeddings|vector database^,vector store^,pinecone^,weaviate^,qdrant^,milvus^,chroma^,pgvector^,embeddings,embedding,faiss^,semantic search^,knowledge base,rag
graph-db|Graph database|1.5|1.5|coral|A store for queries across linked entities|graph database^,neo4j^,knowledge graph^,neptune^,relations,social graph
time-series|Time series database|1.6|1.1|green|A store for measurements indexed by time|influxdb^,timescaledb^,time series database^,metrics store^,prometheus,metrics,tsdb^,victoriametrics^
ledger|Ledger|1.9|1.1|gold|An append-only record of transactions|blockchain^,ethereum^,bitcoin^,smart contract^,audit trail,event store^,immutable log,web3
backup|Backup|1.4|1.3|slate|A point-in-time copy for data recovery|backups^,snapshot,snapshots,disaster recovery,glacier^,cold storage^,sauvegarde^,tape
spreadsheet|Spreadsheet|1.5|1.2|green|A table for manual edits and calculations|excel^,google sheets^,csv,table,sheet,tableur,csv file^,csv export^,csv import^`);

add('messaging', 'Messaging', `
queue|Message queue|2|1.1|gold|A queue where one worker handles each job|message queue^,rabbitmq^,sqs^,job queue^,task queue^,activemq,broker,message broker^,mq,file d'attente^,queues^,service bus queue^,dead letter queue^,dlq^,buffer queue,celery queue,bullmq^,nats
stream|Event stream|2|1.4|coral|An ordered log that consumers can replay|kafka^,event stream^,kinesis^,event log,pulsar^,redpanda^,streaming,event hub^,event hubs^,stream processing,flink,spark streaming,change data capture,cdc,debezium,flux
pubsub|Pub/sub topic|1.6|1.4|violet|A topic that sends messages to each subscriber|pub sub^,topic^,topics^,sns^,publish subscribe^,broadcast,mqtt^,mosquitto,fan out,notifier hub,event grid^,diffusion
event-bus|Event bus|2|1.2|teal|A broker that routes events by rule|event bus^,bus^,service bus^,eventbridge^,message bus^,esb^,integration bus^,middleware,integration,enterprise service bus^
email|Email|1.4|1.1|blue|A service that delivers messages to mailboxes|mail,smtp,sendgrid,mailgun,ses,e mail,mailbox,inbox,newsletter,email service,mail server,courriel,mailchimp,resend,postmark,gmail,outlook
chat|Chat|1.5|1.1|green|A channel for two-way conversations|sms,messaging,message,whatsapp,telegram,slack,discord,messenger,twilio,conversation,live chat,teams,messagerie,social media,social networks,comments,forum
notification|Push notification|1.2|1.2|gold|An alert sent to a device or app|push notification^,push notifications^,notifications,push,fcm,apns,reminder,reminders,onesignal
webhook|Webhook|1.3|1.2|coral|An HTTP callback triggered by an event|webhooks^,callback,hook,callbacks`);

add('ai', 'AI', `
brain|AI model|1.6|1.5|gold|A model that generates content or embeddings|llm^,ai,ai model^,language model^,gpt,openai^,claude^,anthropic^,gemini^,mistral^,llama^,chatgpt^,model,inference,ia,ai service^,ollama^,openrouter^,deepseek^,generative ai^,genai^,intelligence artificielle,model api^
agent|AI agent|1.3|1.3|violet|An assistant that chooses and calls tools|ai agent^,bot,chatbot^,robot,assistant^,voice assistant^,copilot^,agents^,autonomous agent^,crawler bot,rpa,langchain,discord bot^,telegram bot^
neural-net|Machine learning|1.8|1.3|violet|A model for classification, prediction or ranking|machine learning^,ml^,ml model^,neural network^,training,model training^,deep learning^,recommendation,recommendation engine^,recommender^,classifier,prediction,fraud detection^,pytorch,tensorflow,sagemaker^,mlops^,feature store
microphone|Speech to text|1.1|1.1|violet|A service that transcribes spoken words|stt^,speech to text^,transcription^,whisper^,voice input,speech recognition^,asr^,audio input,voice,podcast,recorder
speaker|Text to speech|1.2|1.2|violet|A service that reads text aloud|tts^,text to speech^,voice output,speech synthesis^,audio,sound,music,audio output,elevenlabs,smart speaker
vision|Computer vision|1.4|1.2|teal|A model that extracts information from images|computer vision^,ocr^,image recognition^,object detection^,face recognition^,eye,image analysis^,document ai
tools|Agent tools|1.4|1.1|coral|A set of functions an agent can call|tool,toolbox,mcp^,mcp server^,plugin,plugins,sdk,cli tool,utilities,tool calling^,extension,library,framework`);

add('security', 'Security', `
auth|Authentication|1.2|1.2|gold|A service that verifies credentials and issues tokens|authentication^,authorization^,authorisation^,login,sign in,oauth^,oidc^,sso^,auth0^,keycloak^,cognito^,okta^,auth service^,auth server^,authentification^,password,jwt^,access,session,permissions,two factor,mfa^,firebase auth^,clerk
vault|Secrets vault|1.3|1.2|slate|A protected store for keys and passwords|secrets^,secret manager^,secrets manager^,kms^,key management^,key vault^,hsm^,safe,coffre fort,credentials,encryption,parameter store
identity|Identity directory|1.3|1.1|blue|A directory of accounts, roles and groups|identity provider^,idp^,ldap^,active directory^,directory,iam^,profile,user directory^,user profile^,kyc^,identity service^,accounts,account,annuaire,user management
shield|Security policy|1.2|1.1|green|A control that enforces security policies|security^,antivirus,siem^,protection,compliance,policy,policy engine^,opa,guard,guardrails^,sécurité,zero trust,audit
certificate|Certificate|1.3|1.1|gold|A credential linking an identity to a public key|tls,ssl,certificate authority^,ca,pki^,let's encrypt^,contract,licence,license,diploma,signature,certificat`);

add('ops', 'Development and operations', `
monitoring|Monitoring|1.9|1.2|green|A system for tracking service health and performance|monitor,observability^,grafana^,datadog^,new relic,cloudwatch^,dashboard,dashboards,apm,supervision,tracing,jaeger,opentelemetry,health check,uptime,nagios,zabbix
logs|Logs|1.4|1.2|slate|A searchable record of application events|logging^,log aggregator^,loki^,logstash^,fluentd^,log server^,journal,journaux,audit log^,audit logs^,log,syslog
alert|Alert|1.1|1.1|red|A warning that requires an operator’s attention|alerts^,alerting^,alertmanager^,alarm,pagerduty^,incident,opsgenie,on call,alerte
cicd|CI/CD pipeline|2|1.2|coral|A pipeline for building, testing and deploying code|ci cd^,ci^,cd,continuous integration^,github actions^,gitlab ci^,jenkins^,build pipeline^,pipeline,build server^,argocd^,argo cd^,deployment pipeline^,circleci^,release,build,terraform
git|Code repository|1.5|1.1|coral|A project’s source code and revision history|github^,gitlab^,repo,git repository^,source code^,code repository^,bitbucket^,version control^,code source,source control^
registry|Image registry|1.7|1.2|blue|A repository for versioned container images|container registry^,docker registry^,docker hub^,ecr^,image registry^,artifact registry^,package registry^,npm,artifactory^,nexus,harbor^,registry
config|Configuration|1.4|1.2|slate|A set of runtime settings|configuration^,settings^,config server^,config map^,configmap,preferences,control panel,parameters,paramètres,rules,rules engine^
terminal|Terminal|1.5|1.2|green|A command line for scripts and administration|cli^,command line^,console,shell,bash,ssh,script,scripts,terminal app
flag|Feature flag|1.1|1.1|coral|A switch for enabling features at runtime|feature flags^,feature flag^,launchdarkly^,ab test,a b testing^,experiment,milestone,goal`);

add('business', 'Business and locations', `
shop|Shop|2.3|1.8|teal|A merchant selling products or services|store front,retail store,merchant,boutique,seller,vendor,marketplace,e commerce,ecommerce,restaurant,commerce,online store,market
bank|Bank|1.7|1.4|gold|A financial institution that manages accounts|banque,bank api^,open banking^,online banking^,internet banking^,mobile banking^,banking,government,tax office,court,ministry,institution,central bank
payment|Payment|1.4|1.2|violet|A provider that processes charges and refunds|payments,stripe^,paypal^,payment gateway^,payment service^,payment provider^,credit card^,card,checkout,billing,visa,mastercard,adyen,mobile money^,card network^,card scheme^,paiement^,payment processor^,subscription,psp^
money|Money|1.3|1.2|gold|An amount, account balance or spending limit|coins,cash,wallet,revenue,cost,price,pricing,budget,currency,finance,accounting,comptabilité,salary,payroll,invoice total
building|Company|1.5|1.4|slate|A supplier, client or partner organization|office,company,business,enterprise,organisation,organization,headquarters,partner,supplier,fournisseur,corporate,entreprise,agency,tenant,b2b,third party
factory|Factory|1.8|1.4|coral|A site for manufacturing or industrial automation|plant,usine,manufacturing,industry,production line,mes,scada
home|Home|1.5|1.4|coral|A household or residential network|house,maison,residence,smart home,household,property,real estate
hospital|Hospital|1.6|1.3|red|A healthcare provider or medical facility|clinic,health,pharmacy,medical,hôpital,ehr,emr,healthcare
school|School|1.7|1.3|gold|An institution that manages courses and enrollment|university,college,campus,école,lms,classroom,learning,course,courses,education
truck|Delivery service|2|1.1|blue|A carrier responsible for delivering orders|delivery^,shipping^,shipment,logistics^,courier,carrier,livraison^,transport,dhl,fedex,ups,shipping service^,delivery service^
package|Product or order|1.3|1.3|gold|A product in stock or on order|parcel,inventory^,stock^,product,products,order,orders,goods,item,colis,commande,inventaire^,catalog,catalogue,fulfilment,fulfillment,warehouse management^,order service^
cart|Shopping cart|1.4|1.1|coral|A collection of items awaiting checkout|shopping cart^,basket,panier^,shopping basket^,cart service^
document|Document|1.3|1.2|blue|A single file, form or report|documents,file,pdf^,invoice^,invoices^,report^,reports^,form,facture^,receipt,article,content,cms^,note,artifact,markdown,rapport^,word,readme,template,reporting^
calendar|Calendar|1.4|1.2|coral|A schedule of appointments or reservations|booking^,bookings^,appointment^,appointments^,reservation^,réservation^,schedule,planning,agenda,rendez vous^,event~,events~
map|Map|1.6|1.4|green|A service for location searches and routing|maps^,location^,geolocation^,gis^,google maps^,position,carte,address,geocoding^,places,itinerary,routing
analytics|Analytics|1.6|1.2|violet|A service that turns business data into reports|analytics service^,business intelligence^,bi^,statistics,stats,kpi,tableau^,power bi^,metabase^,looker^,chart,insights,analytique,data analysis^,google analytics^
video|Video|1.6|1.1|coral|A service for video processing or streaming|video service^,youtube^,netflix,video streaming^,transcoder^,transcoding^,encoder,media,media server^,movie,film,zoom,webrtc,vod^,live video^
picture|Images|1.4|1.1|teal|A collection of photos, thumbnails or avatars|image,images,photo,photos,gallery,thumbnail,thumbnails,image service^,image processing^,avatar`);

add('basic', 'General', `
external|External system|1.4|1.1|slate|A system outside the application boundary|external system^,external service^,external~,external api^,third party system^,third party service^,third party api^,provider~,vendor api^
component|Component|1.4|1.3|blue|A module within a larger application|building block,block,part,brick,composant,class,object,controller,adapter,port adapter,domain model,use cases,factory class
interface|Interface|1|1|teal|A contract between software components|port,contract interface,socket,connector,plug,interface port
usecase|Use case|1.8|1.1|gold|A task a user needs to complete|use case^,feature,action,task,activity,cas d'utilisation^
decision|Decision|1.3|1.3|gold|A condition that determines the next step|condition,if,choice,check,validate,validation,approval,décision,switch case,review
start|Start or end|1|1|green|An entry or exit point in a process|begin,end,stop,début,fin,finish,done,success,entry,exit
step|Step|1.5|1.1|slate|A single action in a process|process,étape,operation,phase
note|Note|1.2|1.1|gold|An explanation or constraint on an element|comment,remark,reminder note,annotation,sticky note
idea|Idea|1.1|1.1|gold|A proposed change or design option|light bulb,insight,innovation,electricity,power,energy,suggestion
junction|Junction|.6|.6|slate|A point where connections split or merge|join,fork,merge point`);

export const COLORS = { blue: '#3b82f6', teal: '#17b3a0', gold: '#e0ad3f', coral: '#ee6b5f', violet: '#8b6cf0', green: '#2fbf74', red: '#f0443a', slate: '#7c8aa3' };
