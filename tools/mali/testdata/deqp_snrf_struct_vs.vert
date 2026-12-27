precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying float out0;


struct Pos { float a, b, c; };

Pos func (Pos p)
{
    return Pos(-p.a, -p.b, -p.c);
}

void main()
{
    Pos p = Pos(in0.x, in0.y, in0.z);
    p = func(p);
    out0 = p.a + p.b + p.c;
    gl_Position = dEQP_Position;

}
