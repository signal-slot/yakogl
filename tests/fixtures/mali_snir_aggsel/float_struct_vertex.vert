precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying float out0;


struct Pos { float a, b, c; };

float func (Pos p)
{
    return -(p.a + p.b + p.c);
}

void main()
{
    Pos p = Pos(in0.x, in0.y, in0.z);
    out0 = func(p);
    gl_Position = dEQP_Position;

}
