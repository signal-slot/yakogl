#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
float f(vec2 p){ if (frag[12].w > 0.0) return 1.0; vec2 sc = (abs((M * vec3(p,1.0)).xy) - frag[8].xy); sc = vec2(0.5,0.5) - sc * frag[8].zw; return clamp(sc.x,0.0,1.0)*clamp(sc.y,0.0,1.0);}
void main(){ gl_FragColor = vec4(f(p)); }
