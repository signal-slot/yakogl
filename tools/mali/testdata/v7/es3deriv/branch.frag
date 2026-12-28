#version 300 es
precision highp float; precision highp int;
in highp vec4 v; layout(location=0) out highp vec4 o; void main(){ highp vec4 t=vec4(0.0); if(v.x>0.0){ t=dFdx(v)*3.0; } t.xy+=dFdy(v.zw*v.x); o=t+fwidth(v.x); }
