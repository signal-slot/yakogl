precision mediump float;
varying highp vec4 vh;
uniform highp mat3 m;
uniform highp vec3 w;
uniform sampler2D s;
void main() { vec3 t = texture2D(s, (m * vh.xyz).xy).xyz; gl_FragColor = vec4(step(w, t), 1.0); }
