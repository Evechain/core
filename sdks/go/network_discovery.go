package evechainsdk

import (
 "context"
 "encoding/json"
 "fmt"
 "io"
 "net"
 "net/http"
 "net/url"
 "sort"
 "strings"
 "time"
)

const maxUint64 = ^uint64(0)

type DiscoverySigner struct {
 SignerID string `json:"signer_id"`
 NodeID string `json:"node_id"`
 SignerPubkeyHex string `json:"signer_pubkey_hex"`
 Weight uint64 `json:"weight"`
 Active bool `json:"active"`
 JoinedEpoch uint64 `json:"joined_epoch"`
}
type DiscoverySignature struct {
 SignerID string `json:"signer_id"`
 Signature string `json:"signature"`
}
type DiscoveryRPC struct {
 URL string `json:"url"`
 OperatorID string `json:"operator_id"`
 NodeID string `json:"node_id"`
 PeerID string `json:"peer_id"`
}
type NetworkManifestV2 struct {
 ManifestVersion uint16 `json:"manifest_version"`
 Profile string `json:"profile"`
 NetworkID string `json:"network_id"`
 GenesisCommitment string `json:"genesis_commitment"`
 ProtocolVersion string `json:"protocol_version"`
 SignerEpoch uint64 `json:"signer_epoch"`
 SignerSetHash string `json:"signer_set_hash"`
 QuorumThresholdBps uint16 `json:"quorum_threshold_bps"`
 Sequence uint64 `json:"sequence"`
 PreviousManifestHash *string `json:"previous_manifest_hash"`
 IssuedAtMs uint64 `json:"issued_at_ms"`
 ExpiresAtMs uint64 `json:"expires_at_ms"`
 RPCEndpoints []DiscoveryRPC `json:"rpc_endpoints"`
 BootstrapPeers []string `json:"bootstrap_peers"`
 Signatures []DiscoverySignature `json:"signatures"`
}
type NetworkDiscoveryOptions struct {
 Profile string
 NetworkID string
 GenesisCommitment string
 ProtocolVersion string
 SignerEpoch uint64
 SignerSetHash string
 QuorumThresholdBps uint16
 ManifestSequence uint64
 PreviousManifestHash string
 TrustedSigners []DiscoverySigner
 ManifestURLs []string
 AllowedRPCHosts []string
 HTTPClient *http.Client
}
type VerifiedRPCProvider struct {
 URL string
 OperatorID string
 NodeID string
 PeerID string
 Height uint64
 StateRoot string
}
type DiscoveredNetwork struct {
 Manifest NetworkManifestV2
 ManifestHash string
 BaseURL string
 Providers []VerifiedRPCProvider
}

func discoveryHTTPClient(custom *http.Client) *http.Client {
 if custom != nil {
  clone := *custom
  clone.CheckRedirect = func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }
  if clone.Timeout == 0 { clone.Timeout = 8*time.Second }
  return &clone
 }
 return &http.Client{Timeout:8*time.Second, CheckRedirect:func(_ *http.Request,_ []*http.Request) error{return http.ErrUseLastResponse}}
}
func allowedHostMap(hosts []string) map[string]bool {
 out:=map[string]bool{}
 for _,h:=range hosts { out[strings.ToLower(strings.TrimSuffix(strings.TrimSpace(h),"."))]=true }
 return out
}
func validateDiscoveryURL(raw string, allowed map[string]bool, requireAllowed bool) (*url.URL,error) {
 u,err:=url.Parse(raw)
 if err!=nil || u.Scheme!="https" || u.Hostname()=="" || u.User!=nil || u.RawQuery!="" || u.Fragment!="" {
  return nil,fmt.Errorf("endpoint must be an HTTPS URL without credentials, query or fragment")
 }
 host:=strings.ToLower(strings.TrimSuffix(u.Hostname(),"."))
 ip:=net.ParseIP(host)
 if ip!=nil {
  if ip.IsLoopback() || ip.IsPrivate() || ip.IsLinkLocalUnicast() || ip.IsLinkLocalMulticast() || ip.IsUnspecified() || ip.IsMulticast() || ip.Equal(net.IPv4(255, 255, 255, 255)) {
   return nil,fmt.Errorf("private or reserved IP endpoints are forbidden")
  }
 } else if host=="localhost" || strings.HasSuffix(host,".localhost") || strings.HasSuffix(host,".local") || strings.HasSuffix(host,".internal") {
  return nil,fmt.Errorf("local hostnames are forbidden")
 }
 if requireAllowed && !allowed[host] { return nil,fmt.Errorf("RPC hostname %q is not allow-listed",host) }
 return u,nil
}
func discoveryGet(ctx context.Context,c *http.Client,target string,out any) error {
 req,err:=http.NewRequestWithContext(ctx,http.MethodGet,target,nil); if err!=nil{return err}
 req.Header.Set("Accept","application/json"); req.Header.Set("Cache-Control","no-store")
 resp,err:=c.Do(req); if err!=nil{return err}; defer resp.Body.Close()
 if resp.StatusCode<200 || resp.StatusCode>=300 { _,_=io.Copy(io.Discard,io.LimitReader(resp.Body,4096)); return fmt.Errorf("HTTP %d",resp.StatusCode) }
 dec:=json.NewDecoder(io.LimitReader(resp.Body,2<<20)); dec.UseNumber(); return dec.Decode(out)
}
func verifyDiscoveryManifest(m NetworkManifestV2,o NetworkDiscoveryOptions) error {
 protocol:=o.ProtocolVersion; if protocol=="" { protocol=ProtocolVersion }
 if m.ManifestVersion!=2 || strings.ToUpper(m.Profile)!=strings.ToUpper(o.Profile) || m.NetworkID!=o.NetworkID ||
  !strings.EqualFold(m.GenesisCommitment,o.GenesisCommitment) || m.ProtocolVersion!=protocol ||
  m.SignerEpoch!=o.SignerEpoch || m.SignerSetHash=="" || m.Sequence!=o.ManifestSequence ||
  m.QuorumThresholdBps!=o.QuorumThresholdBps {
  return fmt.Errorf("manifest does not match the independently pinned network identity")
 }
 if m.QuorumThresholdBps<6667 || m.QuorumThresholdBps>10000 || m.Sequence==0 ||
  len(m.GenesisCommitment)!=64 || len(m.RPCEndpoints)<2 || len(m.BootstrapPeers)<2 {
  return fmt.Errorf("manifest has invalid quorum, identity, RPC or bootstrap fields")
 }
 now:=uint64(time.Now().UnixMilli())
 if m.IssuedAtMs>now || m.ExpiresAtMs<=now || m.ExpiresAtMs<=m.IssuedAtMs ||
  m.ExpiresAtMs-m.IssuedAtMs>uint64((31*24*time.Hour)/time.Millisecond) {
  return fmt.Errorf("manifest has expired or invalid validity period")
 }
 if m.Sequence==1 {
  if m.PreviousManifestHash!=nil && *m.PreviousManifestHash!="" {return fmt.Errorf("initial manifest must not have a predecessor")}
 } else if o.PreviousManifestHash=="" || m.PreviousManifestHash==nil || !strings.EqualFold(*m.PreviousManifestHash,o.PreviousManifestHash) {
  return fmt.Errorf("manifest predecessor is not independently pinned")
 }
 signers:=append([]DiscoverySigner(nil),o.TrustedSigners...)
 sort.Slice(signers,func(i,j int)bool{return signers[i].SignerID<signers[j].SignerID})
 raw,err:=CanonicalJSONBytes(signers); if err!=nil{return err}
 if !strings.EqualFold(Blake3Hex(raw),m.SignerSetHash) || (o.SignerSetHash!="" && !strings.EqualFold(o.SignerSetHash,m.SignerSetHash)) {
  return fmt.Errorf("trusted signer set hash does not match the manifest")
 }
 active:=map[string]DiscoverySigner{}; nodeIDs:=map[string]bool{}; pubkeys:=map[string]bool{}
 var total uint64
 for _,s:=range signers {
  if s.SignerID=="" || s.NodeID=="" || s.SignerPubkeyHex=="" {return fmt.Errorf("trusted signer set contains incomplete record")}
  if s.Active {
   if s.Weight==0 || active[s.SignerID].SignerID!="" || nodeIDs[s.NodeID] || pubkeys[strings.ToLower(s.SignerPubkeyHex)] {return fmt.Errorf("trusted active signer set contains duplicate or invalid signer")}
   if total>^uint64(0)-s.Weight {return fmt.Errorf("trusted signer weight overflow")}
   total+=s.Weight; active[s.SignerID]=s; nodeIDs[s.NodeID]=true; pubkeys[strings.ToLower(s.SignerPubkeyHex)]=true
  }
 }
 if len(active)<4 || total==0 || total>maxUint64/10000 {return fmt.Errorf("trusted signer set is incomplete or exceeds safe weight limits")}
 unsigned:=m; unsigned.Signatures=[]DiscoverySignature{}
 payload,err:=CanonicalJSONBytes(map[string]any{"domain":"evechain/network-manifest/v2","manifest":unsigned}); if err!=nil{return err}
 seen:=map[string]bool{}; var signed uint64
 for _,sig:=range m.Signatures {
  s,ok:=active[sig.SignerID]; if !ok || seen[sig.SignerID] {return fmt.Errorf("manifest contains unknown or duplicate signer")}
  okSig,err:=VerifyEd25519(s.SignerPubkeyHex,payload,sig.Signature); if err!=nil || !okSig{return fmt.Errorf("invalid manifest signature from %s",sig.SignerID)}
  if signed>maxUint64-s.Weight {return fmt.Errorf("signature weight overflow")}
  signed+=s.Weight; seen[sig.SignerID]=true
 }
 if signed*10000<total*uint64(m.QuorumThresholdBps){return fmt.Errorf("manifest signatures do not meet the pinned signer quorum")}
 allowed:=allowedHostMap(o.AllowedRPCHosts)
 urls,nodes,peers,operators,seeds:=map[string]bool{},map[string]bool{},map[string]bool{},map[string]bool{},map[string]bool{}
 for _,p:=range m.RPCEndpoints {
  u,err:=validateDiscoveryURL(p.URL,allowed,true); if err!=nil{return err}
  if u.Path!="" && u.Path!="/" || p.OperatorID=="" || p.NodeID=="" || p.PeerID=="" {return fmt.Errorf("RPC provider identity or URL is invalid")}
  norm:=strings.TrimSuffix(u.String(),"/")
  if urls[norm] || nodes[p.NodeID] || peers[p.PeerID] || operators[p.OperatorID] {return fmt.Errorf("manifest RPC operators, nodes, peers and URLs must be unique")}
  urls[norm]=true;nodes[p.NodeID]=true;peers[p.PeerID]=true;operators[p.OperatorID]=true
 }
 for _,seed:=range m.BootstrapPeers {
  if !strings.HasPrefix(seed,"/") || strings.ContainsAny(seed,"\r\n\x00") || seeds[seed] {return fmt.Errorf("invalid or duplicate bootstrap peer")}
  seeds[seed]=true
 }
 return nil
}

// DiscoverNetwork verifies pinned identity, manifest quorum and each advertised RPC before returning providers.
func DiscoverNetwork(ctx context.Context,o NetworkDiscoveryOptions)(DiscoveredNetwork,error){
 var out DiscoveredNetwork
 if len(o.ManifestURLs)==0{return out,fmt.Errorf("at least one manifest mirror URL is required")}
 c:=discoveryHTTPClient(o.HTTPClient); var chosen *NetworkManifestV2; chosenHash:=""
 for _,raw:=range o.ManifestURLs {
  if _,err:=validateDiscoveryURL(raw,nil,false);err!=nil{continue}
  var m NetworkManifestV2
  if err:=discoveryGet(ctx,c,raw,&m);err!=nil{continue}
  if err:=verifyDiscoveryManifest(m,o);err!=nil{continue}
  data,err:=CanonicalJSONBytes(m);if err!=nil{return out,err};hash:=Blake3Hex(data)
  if chosen!=nil && hash!=chosenHash{return out,fmt.Errorf("manifest mirrors disagree for pinned sequence")}
  copy:=m;chosen=&copy;chosenHash=hash
 }
 if chosen==nil{return out,fmt.Errorf("no manifest mirror returned a valid signed manifest for the pinned identity")}
 allowed:=allowedHostMap(o.AllowedRPCHosts);roots:=map[uint64]string{}
 for _,p:=range chosen.RPCEndpoints {
  u,err:=validateDiscoveryURL(p.URL,allowed,true);if err!=nil{continue}
  base:=strings.TrimSuffix(u.String(),"/")
  var info,status,consensus map[string]any
  if discoveryGet(ctx,c,base+"/v1/network/info",&info)!=nil || discoveryGet(ctx,c,base+"/v1/network/status",&status)!=nil || discoveryGet(ctx,c,base+"/v1/consensus/status",&consensus)!=nil {continue}
  records:=[]map[string]any{info,status,consensus};valid:=true
  for _,r:=range records {
   if strings.ToUpper(fmt.Sprint(r["profile"]))!=strings.ToUpper(o.Profile) || fmt.Sprint(r["network_id"])!=o.NetworkID ||
    !strings.EqualFold(fmt.Sprint(r["genesis_commitment"]),o.GenesisCommitment) || fmt.Sprint(r["protocol_version"])!=chosen.ProtocolVersion {valid=false}
  }
  if !valid || fmt.Sprint(info["node_id"])!=p.NodeID || fmt.Sprint(info["peer_id"])!=p.PeerID ||
   fmt.Sprint(info["quorum_threshold_bps"])!=fmt.Sprint(chosen.QuorumThresholdBps) ||
   fmt.Sprint(consensus["epoch"])!=fmt.Sprint(chosen.SignerEpoch) ||
   !strings.EqualFold(fmt.Sprint(consensus["signer_set_hash"]),chosen.SignerSetHash) {continue}
  height,ok:=status["height"].(json.Number);if !ok{continue}; h64,err:=height.Int64();if err!=nil || h64<0{continue}
  root:=fmt.Sprint(status["state_root"]);if len(root)!=64{continue}
  if previous,exists:=roots[uint64(h64)];exists && !strings.EqualFold(previous,root){return out,fmt.Errorf("RPC providers disagree on state root at height %d",h64)}
  roots[uint64(h64)]=root
  out.Providers=append(out.Providers,VerifiedRPCProvider{URL:base,OperatorID:p.OperatorID,NodeID:p.NodeID,PeerID:p.PeerID,Height:uint64(h64),StateRoot:root})
 }
 if len(out.Providers)<2{return DiscoveredNetwork{},fmt.Errorf("fewer than two verified independent RPC providers are healthy")}
 sort.Slice(out.Providers,func(i,j int)bool{return out.Providers[i].Height>out.Providers[j].Height})
 out.Manifest=*chosen;out.ManifestHash=chosenHash;out.BaseURL=out.Providers[0].URL
 return out,nil
}

func NewClientFromDiscovery(ctx context.Context,o NetworkDiscoveryOptions,identity ClientIdentity)(*Client,DiscoveredNetwork,error){
 network,err:=DiscoverNetwork(ctx,o);if err!=nil{return nil,DiscoveredNetwork{},err}
 client:=NewClient(network.BaseURL,identity,network.Manifest.NetworkID)
 return client,network,nil
}
