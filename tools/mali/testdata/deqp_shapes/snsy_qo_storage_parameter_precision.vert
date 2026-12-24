precision mediump float;
attribute highp vec4 dEQP_Position;


float foo0 (const in lowp float x)
{
    return x + 1.0;
}

void foo1 ( out mediump float x)
{
    x = 1.0;
}

float foo2 ( inout mediump float x)
{
    return x + 1.0;
}

void main()
{
    
    float result;
    foo1(result);
    float x0 = foo0(1.0);
    foo2(result);
    gl_Position = dEQP_Position;

}
