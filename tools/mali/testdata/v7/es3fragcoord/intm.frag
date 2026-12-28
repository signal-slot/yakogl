#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ int x=int(gl_FragCoord.x); o=vec4(float(x%3)); }
