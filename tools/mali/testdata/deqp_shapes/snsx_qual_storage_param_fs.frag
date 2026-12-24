precision mediump float;


float foo0 (const in float x)
{
    return x + 1.0;
}

void foo1 ( out float x)
{
    x = 1.0;
}

float foo2 ( inout float x)
{
    return x + 1.0;
}

void main()
{
    
    float result;
    foo1(result);
    float x0 = foo0(1.0);
    foo2(result);
    gl_FragColor = vec4(1.0);

}
