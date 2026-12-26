precision mediump float;
attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying float out0;


struct Pos { float a, b, c; };
struct Line { Pos start, end; };

Line func (Pos p)
{
    return Line(p, Pos(-p.a, -p.b, -p.c));
}

float sum (Pos p)
{
    return (p.a + p.b + p.c);
}

void main()
{
    Pos p = Pos(in0.x, in0.y, in0.z);
    Line line = func(p);
    out0 = sum(line.start) + (2.0 * sum(line.end));
    gl_Position = dEQP_Position;

}
