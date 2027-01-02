precision mediump float; varying highp vec4 vh; uniform mat3 um;
mat3 z = mat3(0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25);

void main() { z[1] = vh.xyz; gl_FragColor = vec4(z[0] + z[1], 1.0) + vec4(0.0); }
