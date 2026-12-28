#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
mediump vec4 f(mediump vec4 a){ return a*a.x; }
void main(){ o=f(gl_FragCoord); }
