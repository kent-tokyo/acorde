//! The grace notes each BWW embellishment name stands for, in pipe notation: `g` low G, `a` low
//! A, `b` to `f`, `G` high G and `A` high A.

pub(super) const EMBELLISHMENTS: &str = "\
    ag=a bg=b cg=c dg=d eg=e fg=f gg=G tg=A dblg=Ggd dbla=Gad dbb=Gbd dbc=Gcd dbd=Gde dbe=Gef \
    dbf=GfG dbhg=Gf dbha=AG tdblg=Agd tdbla=Aad tdbb=Abd tdbc=Acd tdbd=Ade tdbe=Aef tdbf=AfG \
    hdblg=gd hdbla=ad hdbb=bd hdbc=cd hdbd=de hdbe=ef hdbf=fG strlg=g strla=a strb=b strc=c \
    strd=d stre=e strf=f strhg=G gstla=Gag gstb=Gbg gstc=Gcg gstd=Gdg lgstd=Gdc gste=Gea \
    gstf=Gfe tstla=Aag tstb=Abg tstc=Acg tstd=Adg ltstd=Adc tste=Aea tstf=Afe tsthg=AGf hstla=ag \
    hstb=bg hstc=cg hstd=dg lhstd=dc hste=ea hstf=fe hsthg=Gf grp=gdg hgrp=dg grpb=gbg \
    ggrpla=Gagdg ggrpb=Gbgdg ggrpc=Gcgdg ggrpd=Gdgdg ggrpdb=Gdgbg ggrpe=Gegdg ggrpf=Gfgfg \
    tgrpla=Aagdg tgrpb=Abgdg tgrpc=Acgdg tgrpd=Adgdg tgrpdb=Adgbg tgrpe=Aegdg tgrpf=Afgfg \
    tgrphg=AGgfg hgrpla=agdg hgrpb=bgdg hgrpc=cgdg hgrpd=dgdg hgrpdb=dgbg hgrpe=egdg hgrpf=fgfg \
    hgrphg=Ggdg hgrpha=Agdg tar=gdge tarb=gbge htar=dge bubly=gdgcg hbubly=dgcg brl=gag abr=agag \
    gbr=Gagag tbr=Aagag thrd=gdc hvthrd=gdgc hthrd=dc hhvthrd=dgc pella=Gaeag pelb=Gbebg \
    pelc=Gcecg peld=Gdedg lpeld=Gdedc pele=Gefea pelf=GfGfe tpella=Aaeag tpelb=Abebg tpelc=Acecg \
    tpeld=Adedg ltpeld=Adedc tpele=Aefea tpelf=AfGfe tpelhg=AGAGf hpella=aeag hpelb=bebg \
    hpelc=cecg hpeld=dedg lhpeld=dedc hpele=efea hpelf=fGfe hpelhg=GAGf st2la=gag st2b=gbg \
    st2c=gcg st2d=gdg lst2d=cdc st2e=aea st2f=efe st2hg=fGf st2ha=GAG gst2la=Gagag gst2b=Gbgbg \
    gst2c=Gcgcg gst2d=Gdgdg lgst2d=Gdcdc gst2e=Geaea gst2f=Gfefe tst2la=Aagag tst2b=Abgbg \
    tst2c=Acgcg tst2d=Adgdg ltst2d=Adcdc tst2e=Aeaea tst2f=Afefe tst2hg=AGfGf hst2la=agag \
    hst2b=bgbg hst2c=cgcg hst2d=dgdg lhst2d=dcdc hst2e=eaea hst2f=fefe hst2hg=GfGf hst2ha=AGAG \
    st3la=gagag st3b=gbgbg st3c=gcgcg st3d=gdgdg lst3d=cdcdc st3e=aeaea st3f=efefe st3hg=fGfGf \
    st3ha=GAGAG gst3la=Gagagag gst3b=Gbgbgbg gst3c=Gcgcgcg gst3d=Gdgdgdg lgst3d=Gdcdcdc \
    gst3e=Geaeaea gst3f=Gfefefe tst3la=Aagagag tst3b=Abgbgbg tst3c=Acgcgcg tst3d=Adgdgdg \
    ltst3d=Adcdcdc tst3e=Aeaeaea tst3f=Afefefe tst3hg=AGfGfGf hst3la=agagag hst3b=bgbgbg \
    hst3c=cgcgcg hst3d=dgdgdg lhst3d=dcdcdc hst3e=eaeaea hst3f=fefefe hst3hg=GfGfGf \
    hst3ha=AGAGAG dlg=dg dla=da db=db dc=dc elg=eg ela=ea eb=eb ec=ec ed=ed flg=fg fla=fa fb=fb \
    fc=fc fd=fd fe=fe glg=Gg gla=Ga gb=Gb gc=Gc gd=Gd ge=Ge gf=Gf tlg=Ag tla=Aa tb=Ab tc=Ac \
    td=Ad te=Ae tf=Af thg=AG";
