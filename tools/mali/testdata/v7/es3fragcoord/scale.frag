#version 300 es
precision highp float;
precision highp int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ o=vec4(gl_FragCoord.xy/vec2(64.0,48.0),0.0,1.0); }
