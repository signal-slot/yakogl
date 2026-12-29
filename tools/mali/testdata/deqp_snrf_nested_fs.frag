precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying vec3 in0;
uniform float ref_out0;
float out0;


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
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
