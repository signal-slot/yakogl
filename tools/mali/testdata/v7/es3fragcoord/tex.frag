#version 300 es
precision mediump float;
precision mediump int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
uniform sampler2D s;
void main(){ o=texture(s,gl_FragCoord.xy*0.02); }
