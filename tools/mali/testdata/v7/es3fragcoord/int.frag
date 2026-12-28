#version 300 es
precision highp float;
precision highp int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ ivec2 p=ivec2(gl_FragCoord.xy); o=vec4(float(p.x&1),float(p.y&1),0.0,1.0); }
