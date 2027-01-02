precision highp float; attribute highp vec4 a; attribute highp vec4 vh; varying highp vec4 vo; uniform mat3 um;
mat3 z = mat3(0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25);

void main() { z = um; vo = vec4(z[0] + z[1], 1.0) + vec4(0.0); gl_Position = a; }
