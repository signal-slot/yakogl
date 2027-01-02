precision highp float; attribute highp vec4 a; attribute highp vec4 vh; varying highp vec4 vo; uniform mat4 um;
mat4 z = mat4(0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25, 1.625, 2.0, 0.375, 0.75, 1.125, 1.5, 1.875);

void main() { if (vh.x > 0.0) z = mat4(0.75, 1.125, 1.5, 1.875, 0.25, 0.625, 1.0, 1.375, 1.75, 0.125, 0.5, 0.875, 1.25, 1.625, 2.0, 0.375); vo = z[0] + z[1] + vec4(0.0); gl_Position = a; }
