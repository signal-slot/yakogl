attribute highp vec4 dEQP_Position;

struct Inner {mediump vec4 c;};
struct Struct {mediump vec4 a; Inner b;};
uniform Struct val;
varying mediump float res;
void main()
{
    res = val.a.x;
    gl_Position = dEQP_Position;

}
