#version 300 es
precision highp float;
precision highp int;
in highp vec4 v; in mediump vec4 m;
layout(location=0) out mediump vec4 o;
void main(){ o=vec4(dFdx(gl_FragCoord.x),dFdy(gl_FragCoord.y),fwidth(gl_FragCoord.z),1.0); }
