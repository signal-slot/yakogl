#version 100
precision highp float;
uniform vec4 frag[14];
uniform sampler2D tex;
varying vec2 p;
#define M mat3(frag[0].xyz, frag[1].xyz, frag[2].xyz)
float sd(vec2 pt, vec2 e, float r){ vec2 d = abs(pt) - (e - vec2(r,r)); return length(max(d,0.0)) - r; }
float f(vec2 p){ if (frag[12].w > 0.0) { vec2 pt = (M * vec3(p,1.0)).xy; float d = sd(pt, frag[8].xy, frag[12].w); return d*2.0; } return p.x; }
void main(){ gl_FragColor = vec4(f(p)); }
