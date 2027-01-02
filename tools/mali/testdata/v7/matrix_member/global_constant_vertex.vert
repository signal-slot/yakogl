attribute vec4 a; attribute vec4 b; varying highp vec4 vh; struct U { mat2 b; }; U u; void main() { u.b = mat2(1.0, 2.0, 3.0, 4.0); vh = vec4(u.b * b.xy, u.b[1]); gl_Position = a; }
